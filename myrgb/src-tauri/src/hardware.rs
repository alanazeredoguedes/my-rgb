//! Servidor do OpenRGB e mapeamento das zonas deste PC para os grupos do MyRGB.

use crate::openrgb::{Client, Controller};
use crate::state::GROUPS;
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

fn home() -> PathBuf {
    PathBuf::from(std::env::var("HOME").unwrap_or_default())
}

/// Onde esta o OpenRGB: $MYRGB_OPENRGB, ~/.local/share/myrgb/OpenRGB.AppImage ou a pasta do projeto.
fn openrgb_path() -> Result<PathBuf, String> {
    if let Some(p) = std::env::var_os("MYRGB_OPENRGB") {
        return Ok(PathBuf::from(p));
    }
    [
        home().join(".local/share/myrgb/OpenRGB.AppImage"),
        home().join("Dev/my-led/openrgb/OpenRGB_1.1_x86_64.AppImage"),
    ]
    .into_iter()
    .find(|p| p.exists())
    .ok_or_else(|| "OpenRGB nao encontrado (defina MYRGB_OPENRGB)".to_string())
}

/// So o que este PC usa: menos threads no OpenRGB, deteccao mais rapida e nenhum
/// "cutucao" em barramentos I2C de dispositivos que nao existem aqui.
/// O teclado (chip SONiX, USB 05ac:024f) responde ao driver do "Valkyrie VK99". O do
/// "Keychron Gaming Keyboard 1" tambem o reconhece, mas nao tem modo Direct: fica de fora.
const DETECTORS: [&str; 4] =
    ["Corsair DRAM", "Corsair Vengeance RGB DRAM", "MSI Mystic Light MS_7C56", "Valkyrie VK99"];

/// Configuracao propria do OpenRGB para o MyRGB (~/.config/myrgb/openrgb), criada a
/// partir da do OpenRGB normal: copia os tamanhos das zonas e liga so os DETECTORS.
/// A configuracao do OpenRGB normal nao e alterada.
fn openrgb_config() -> Option<PathBuf> {
    let dir = home().join(".config/myrgb/openrgb");
    let src = home().join(".config/OpenRGB");
    let exists = dir.join("OpenRGB.json").exists();
    let from = if exists { &dir } else { &src };
    let mut settings: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(from.join("OpenRGB.json")).ok()?).ok()?;
    let before = settings.clone();
    let detectors = settings.pointer_mut("/Detectors/detectors")?.as_object_mut()?;
    for (name, on) in detectors.iter_mut() {
        *on = serde_json::Value::Bool(DETECTORS.contains(&name.as_str()));
    }
    if exists && settings == before {
        return Some(dir); // ja esta com os DETECTORS atuais
    }
    std::fs::create_dir_all(&dir).ok()?;
    if !exists {
        let _ = std::fs::copy(src.join("Configuration.json"), dir.join("Configuration.json"));
    }
    std::fs::write(dir.join("OpenRGB.json"), serde_json::to_string_pretty(&settings).ok()?).ok()?;
    Some(dir)
}

/// Sobe o servidor do OpenRGB, a menos que ja exista um rodando.
pub fn start_server() -> Result<Option<Child>, String> {
    if Client::connect().is_ok() {
        return Ok(None);
    }
    let mut cmd = Command::new(openrgb_path()?);
    cmd.args(["--server", "--noautoconnect"]);
    if let Some(cfg) = openrgb_config() {
        cmd.arg("--config").arg(cfg);
    }
    cmd
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0);
    // Se o MyRGB morrer, o OpenRGB recebe SIGTERM junto (nao fica orfao).
    unsafe {
        cmd.pre_exec(|| {
            libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
            Ok(())
        });
    }
    let child = cmd.spawn().map_err(|e| format!("falha ao iniciar o OpenRGB: {e}"))?;
    Ok(Some(child))
}

/// Envia um sinal ao grupo de processos. O "--" evita que "-PID" seja lido como opcao do kill.
fn signal_group(pid: u32, sig: &str) {
    let _ = Command::new("kill")
        .args(["-s", sig, "--", &format!("-{pid}")])
        .stderr(Stdio::null())
        .status();
}

fn wait_exit(child: &mut Child, limit: Duration) -> bool {
    let start = Instant::now();
    while start.elapsed() < limit {
        if let Ok(Some(_)) = child.try_wait() {
            return true;
        }
        sleep(Duration::from_millis(100));
    }
    false
}

pub fn stop_server(mut child: Child) {
    let pid = child.id();
    signal_group(pid, "TERM");
    if !wait_exit(&mut child, Duration::from_secs(3)) {
        signal_group(pid, "KILL");
        wait_exit(&mut child, Duration::from_secs(2));
    }
}

/// Espera o servidor terminar a deteccao. A RAM (I2C) aparece em ~1 s e a placa
/// MSI (USB) so em ~4,5 s, entao "contagem parada por alguns segundos" nao basta:
/// fica pronto quando os grupos internos aparecem, ou apos 8 s sem mudar a contagem.
/// O teclado pode estar desconectado, entao nao segura o inicio: se aparecer depois,
/// o servico o inclui na checagem periodica.
pub fn wait_ready() -> Result<(Client, Vec<Controller>), String> {
    let start = Instant::now();
    let mut client: Option<Client> = None;
    let mut last: Option<u32> = None;
    let mut stable = 0;
    loop {
        if start.elapsed() > Duration::from_secs(45) {
            return Err("o OpenRGB nao respondeu a tempo".into());
        }
        let mut c = match client.take().map(Ok).unwrap_or_else(Client::connect) {
            Ok(c) => c,
            Err(_) => {
                sleep(Duration::from_millis(500));
                continue;
            }
        };
        match c.count() {
            Ok(n) if n > 0 && last == Some(n) => stable += 1,
            Ok(n) => {
                last = Some(n);
                stable = 0;
            }
            Err(_) => {
                sleep(Duration::from_millis(500));
                continue;
            }
        }
        if stable >= 1 {
            let ctrls = c.controllers().map_err(|e| e.to_string())?;
            let t = targets(&ctrls);
            let complete = GROUPS.iter().filter(|g| **g != "teclado").all(|g| t.iter().any(|x| x.3 == *g));
            if complete || stable >= 16 {
                return Ok((c, ctrls));
            }
        }
        client = Some(c);
        sleep(Duration::from_millis(500));
    }
}

/// O teclado so mostra a cor do PC enquanto a recebe: sem reenvio, volta em instantes
/// ao efeito gravado nele. Com reenvio a cada 1 s a cor fica firme (testado).
pub fn is_keyboard(ctrl: &Controller) -> bool {
    ctrl.name.contains("Valkyrie")
}

/// Qual grupo do MyRGB cada zona representa (mapeado para este PC).
pub fn group_of(ctrl: &Controller, zone: &str) -> Option<&'static str> {
    if zone.contains("DRAM") {
        return Some("ram");
    }
    if is_keyboard(ctrl) {
        return Some("teclado");
    }
    if ctrl.name.contains("MSI") {
        return match zone {
            "JRAINBOW1" => Some("gpu"),
            "JRAINBOW2" | "JRGB1" | "ONBOARD" => Some("gabinete"),
            _ => None,
        };
    }
    None
}

/// O hub de fans do gabinete (no JRAINBOW2) le o sinal com atraso: depois de bits "1",
/// os primeiros bits "0" do canal seguinte viram "1" e a cor "vaza" (vermelho vira roxo
/// claro, verde vira amarelo claro...). Branco e preto funcionam. Zerar os 4 bits finais
/// de cada canal da tempo ao hub de se recuperar; custa ~6% do brilho maximo.
pub fn needs_hub_fix(ctrl: &Controller, zone: &str) -> bool {
    ctrl.name.contains("MSI") && zone == "JRAINBOW2"
}

pub fn hub_fix(c: [u8; 3]) -> [u8; 3] {
    c.map(|v| v.saturating_add(8) & 0xF0) // arredonda para o multiplo de 16 mais proximo
}

/// LEDs da placa de video (JRAINBOW1). A faixa de luz dela nao mistura bem os 3
/// pontinhos de cada LED: cores puras ficam iguais de qualquer angulo, misturas
/// (branco, rosa...) mudam com o angulo - isso e fisico, nao tem correcao.
/// O que ajuda: gama 2,2 so na MISTURA (proporcao entre canais), para cores quase
/// puras (ex.: azul escuro 2047FF) ficarem puras. O brilho fica linear: aplicar a
/// gama nele apagava a placa em brilho baixo.
pub fn is_gpu_zone(ctrl: &Controller, zone: &str) -> bool {
    ctrl.name.contains("MSI") && zone == "JRAINBOW1"
}

pub fn gpu_fix(c: [u8; 3]) -> [u8; 3] {
    let m = *c.iter().max().unwrap() as f32;
    if m == 0.0 {
        return c;
    }
    c.map(|v| (m * (v as f32 / m).powf(2.2)).round() as u8)
}

/// (dispositivo, zona, leds, grupo) de tudo que o MyRGB controla.
pub fn targets(ctrls: &[Controller]) -> Vec<(u32, u32, u32, &'static str)> {
    let mut v = Vec::new();
    for (i, c) in ctrls.iter().enumerate() {
        for (z, zone) in c.zones.iter().enumerate() {
            if let Some(g) = group_of(c, &zone.name) {
                if zone.leds > 0 {
                    v.push((i as u32, z as u32, zone.leds, g));
                }
            }
        }
    }
    v
}

/// Quantidade real de LEDs em cada conector, medida com testes de cor:
/// - JRAINBOW1: placa de video, 33 a 36 LEDs;
/// - JRAINBOW2: hub do gabinete, que manda o MESMO sinal para todas as portas.
///   Fans e cooler tem ~10 LEDs e o cabo de 24 pinos tem 12 linhas (cada endereco
///   e uma linha inteira, da placa-mae ate a fonte); a zona usa o maior: 12.
/// Com o tamanho certo, cada efeito ocupa o aparelho inteiro.
const ZONE_SIZES: [(&str, u32); 2] = [("JRAINBOW1", 36), ("JRAINBOW2", 12)];

/// Ajusta as zonas para ZONE_SIZES. Devolve true se mudou algo (recarregar a lista).
pub fn fix_zone_sizes(client: &mut Client, ctrls: &[Controller]) -> Result<bool, String> {
    let mut changed = false;
    for (dev, ctrl) in ctrls.iter().enumerate() {
        if !ctrl.name.contains("MSI") {
            continue;
        }
        for (z, zone) in ctrl.zones.iter().enumerate() {
            if let Some((_, size)) = ZONE_SIZES.iter().find(|(n, _)| *n == zone.name) {
                if zone.leds != *size {
                    client.resize_zone(dev as u32, z as u32, *size).map_err(|e| e.to_string())?;
                    changed = true;
                }
            }
        }
    }
    Ok(changed)
}

/// Pronto para uso: zonas no tamanho certo e dispositivos no modo Direct.
pub fn prepare(client: &mut Client, ctrls: Vec<Controller>) -> Result<Vec<Controller>, String> {
    let ctrls = if fix_zone_sizes(client, &ctrls)? {
        client.controllers().map_err(|e| e.to_string())?
    } else {
        ctrls
    };
    set_direct_modes(client, &ctrls)?;
    Ok(ctrls)
}

pub fn set_direct_modes(client: &mut Client, ctrls: &[Controller]) -> Result<(), String> {
    let mut devs: Vec<u32> = targets(ctrls).iter().map(|t| t.0).collect();
    devs.dedup();
    for d in devs {
        client.set_custom_mode(d).map_err(|e| e.to_string())?;
    }
    Ok(())
}
