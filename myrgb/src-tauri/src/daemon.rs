//! Servico em segundo plano (`myrgb --daemon`):
//! - mantem o OpenRGB aberto (sem reiniciar = sem piscar e sem espera ao abrir a janela);
//! - desenha os efeitos a ~25 quadros/s com um relogio unico (tudo sincronizado);
//! - com cor fixa, envia uma vez e fica parado esperando mudancas;
//! - atende a janela por um socket Unix em $XDG_RUNTIME_DIR/myrgb.sock (JSON por linha).

use crate::effects;
use crate::hardware::*;
use crate::openrgb::{Client, Controller};
use crate::state::{State, GROUPS};
use serde::Serialize;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::process::Child;
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

const FRAME: Duration = Duration::from_millis(40);
/// Reenvio da cor ao teclado (um pouco menos que a espera de 1 s do laco parado).
const KEEPALIVE: Duration = Duration::from_millis(900);

/// Ultimo quadro enviado a cada dispositivo, e quando.
type Sent = Vec<Option<(Vec<[u8; 3]>, Instant)>>;

pub fn socket_path() -> PathBuf {
    let dir = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    dir.join("myrgb.sock")
}

#[derive(Serialize, Clone, Default)]
pub struct GroupInfo {
    pub id: String,
    pub leds: u32,
}

struct Shared {
    state: State,
    version: u64,
    devices: Vec<String>,
    groups: Vec<GroupInfo>,
}

type Sync = Arc<(Mutex<Shared>, Condvar)>;

fn info_json(s: &Shared) -> Value {
    json!({ "state": s.state, "devices": s.devices, "groups": s.groups })
}

fn describe(shared: &Sync, ctrls: &[Controller]) {
    let t = targets(ctrls);
    let mut s = shared.0.lock().unwrap();
    s.devices = ctrls.iter().map(|c| c.name.clone()).collect();
    s.groups = GROUPS
        .iter()
        .map(|g| GroupInfo { id: g.to_string(), leds: t.iter().filter(|x| x.3 == *g).map(|x| x.2).sum() })
        .collect();
}

fn handle_client(stream: UnixStream, shared: Sync) {
    let Ok(read_half) = stream.try_clone() else { return };
    let mut out = stream;
    for line in BufReader::new(read_half).lines() {
        let Ok(line) = line else { break };
        let reply = match serde_json::from_str::<Value>(&line) {
            Ok(req) => {
                let (lock, cvar) = &*shared;
                let mut s = lock.lock().unwrap();
                match req["cmd"].as_str() {
                    Some("get") => json!({ "ok": true, "info": info_json(&s) }),
                    Some("set") => match serde_json::from_value::<State>(req["state"].clone()) {
                        Ok(st) => {
                            s.state = st;
                            s.version += 1;
                            let _ = s.state.save();
                            cvar.notify_all();
                            json!({ "ok": true, "info": info_json(&s) })
                        }
                        Err(e) => json!({ "ok": false, "error": e.to_string() }),
                    },
                    _ => json!({ "ok": false, "error": "comando desconhecido" }),
                }
            }
            Err(e) => json!({ "ok": false, "error": e.to_string() }),
        };
        if writeln!(out, "{reply}").is_err() {
            break;
        }
    }
}

/// Monta e envia um quadro. So envia o dispositivo se as cores mudaram (ou, no
/// teclado, se passou o tempo de reenvio).
fn render(
    client: &mut Client,
    ctrls: &[Controller],
    state: &State,
    t: f32,
    last: &mut Sent,
) -> std::io::Result<()> {
    last.resize(ctrls.len(), None);
    for (dev, ctrl) in ctrls.iter().enumerate() {
        let groups: Vec<_> = ctrl.zones.iter().map(|z| group_of(ctrl, &z.name)).collect();
        if groups.iter().all(Option::is_none) {
            continue;
        }
        let mut colors = Vec::new();
        for (zone, g) in ctrl.zones.iter().zip(&groups) {
            let n = zone.leds as usize;
            for i in 0..n {
                let mut c = g.map(|g| effects::render(state.light(g), t, zone.pos(i))).unwrap_or([0, 0, 0]);
                if needs_hub_fix(ctrl, &zone.name) {
                    c = hub_fix(c);
                }
                if is_gpu_zone(ctrl, &zone.name) {
                    c = gpu_fix(c);
                }
                colors.push(c);
            }
        }
        let fresh = last[dev]
            .as_ref()
            .is_some_and(|(c, at)| *c == colors && !(is_keyboard(ctrl) && at.elapsed() >= KEEPALIVE));
        if !fresh {
            client.update_leds(dev as u32, &colors)?;
            last[dev] = Some((colors, Instant::now()));
        }
    }
    Ok(())
}

struct Hw {
    client: Client,
    ctrls: Vec<Controller>,
    server: Option<Child>,
}

fn bring_up(server: Option<Child>) -> Result<Hw, String> {
    let server = match server {
        Some(s) => Some(s),
        None => start_server()?,
    };
    let (mut client, ctrls) = wait_ready()?;
    let ctrls = prepare(&mut client, ctrls)?;
    Ok(Hw { client, ctrls, server })
}

pub fn run() -> Result<(), String> {
    let sock = socket_path();
    if UnixStream::connect(&sock).is_ok() {
        println!("MyRGB: o servico ja esta rodando");
        return Ok(());
    }
    let _ = std::fs::remove_file(&sock);

    let shared: Sync = Arc::new((
        Mutex::new(Shared { state: State::load(), version: 0, devices: vec![], groups: vec![] }),
        Condvar::new(),
    ));

    let mut hw = bring_up(None)?;
    describe(&shared, &hw.ctrls);

    // O socket so abre depois do hardware pronto: a janela que conecta ja recebe tudo.
    let listener = UnixListener::bind(&sock).map_err(|e| format!("socket: {e}"))?;
    {
        let shared = shared.clone();
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let shared = shared.clone();
                thread::spawn(move || handle_client(stream, shared));
            }
        });
    }
    println!("MyRGB: servico pronto ({} dispositivos)", hw.ctrls.len());

    let clock = Instant::now();
    let mut last_version = u64::MAX;
    let mut last_sent: Sent = Vec::new();
    let mut last_check = Instant::now();

    loop {
        let frame_start = Instant::now();
        let (state, version) = {
            let s = shared.0.lock().unwrap();
            (s.state.clone(), s.version)
        };

        // A cada 5 s: algum dispositivo apareceu depois? (custa ~1 ms)
        if last_check.elapsed() > Duration::from_secs(5) {
            last_check = Instant::now();
            if let Ok(n) = hw.client.count() {
                if n as usize != hw.ctrls.len() {
                    if let Ok(ctrls) = hw.client.controllers() {
                        if let Ok(ctrls) = prepare(&mut hw.client, ctrls) {
                            hw.ctrls = ctrls;
                        }
                        describe(&shared, &hw.ctrls);
                        last_sent.clear();
                        last_version = u64::MAX;
                    }
                }
            }
        }

        let animated = state.animated();
        let keyboard = hw.ctrls.iter().any(is_keyboard);
        if animated || keyboard || version != last_version {
            let t = clock.elapsed().as_secs_f32();
            if let Err(e) = render(&mut hw.client, &hw.ctrls, &state, t, &mut last_sent) {
                eprintln!("MyRGB: conexao com o OpenRGB perdida ({e}); reconectando");
                // Se o OpenRGB ainda esta vivo, reaproveita; senao sobe outro.
                let mut keep = hw.server.take().and_then(|mut ch| match ch.try_wait() {
                    Ok(None) => Some(ch), // ainda vivo
                    _ => None,
                });
                loop {
                    match bring_up(keep.take()) {
                        Ok(new_hw) => {
                            hw = new_hw;
                            break;
                        }
                        Err(e) => {
                            eprintln!("MyRGB: {e}; tentando de novo em 3 s");
                            thread::sleep(Duration::from_secs(3));
                        }
                    }
                }
                describe(&shared, &hw.ctrls);
                last_sent.clear();
                last_version = u64::MAX;
                continue;
            }
            last_version = version;
        }

        // Espera o proximo quadro (efeito) ou uma mudanca vinda da janela (cor fixa).
        let (lock, cvar) = &*shared;
        let guard = lock.lock().unwrap();
        if guard.version == version {
            let wait = if animated {
                FRAME.saturating_sub(frame_start.elapsed())
            } else {
                Duration::from_secs(1)
            };
            let _ = cvar.wait_timeout(guard, wait);
        }
    }
}
