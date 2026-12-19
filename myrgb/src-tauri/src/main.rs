// MyRGB: interface leve sobre o OpenRGB.
//   myrgb            abre a janela (conversa com o servico; sobe o servico se preciso)
//   myrgb --daemon   servico em segundo plano: OpenRGB + efeitos sincronizados
//   myrgb --apply    aplica a cor salva uma vez e sai (sem servico)

mod daemon;
mod effects;
mod hardware;
mod openrgb;
mod state;

use serde_json::{json, Value};
use state::State;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::thread::sleep;
use std::time::{Duration, Instant};
use tauri::Manager;

/// Conexao da janela com o servico.
struct Ipc {
    reader: BufReader<UnixStream>,
    writer: UnixStream,
}

impl Ipc {
    fn connect() -> std::io::Result<Self> {
        let s = UnixStream::connect(daemon::socket_path())?;
        s.set_read_timeout(Some(Duration::from_secs(5)))?;
        Ok(Ipc { reader: BufReader::new(s.try_clone()?), writer: s })
    }

    fn request(&mut self, req: &Value) -> Result<Value, String> {
        writeln!(self.writer, "{req}").map_err(|e| e.to_string())?;
        let mut line = String::new();
        self.reader.read_line(&mut line).map_err(|e| e.to_string())?;
        if line.is_empty() {
            return Err("o servico fechou a conexao".into());
        }
        let v: Value = serde_json::from_str(&line).map_err(|e| e.to_string())?;
        if v["ok"].as_bool() == Some(true) {
            Ok(v["info"].clone())
        } else {
            Err(v["error"].as_str().unwrap_or("erro no servico").to_string())
        }
    }
}

struct AppCtx(Mutex<Option<Ipc>>);

/// Garante o servico rodando: tenta o systemd do usuario e, se nao houver, sobe direto.
fn start_daemon() {
    let systemd = Command::new("systemctl")
        .args(["--user", "start", "myrgb.service"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if !systemd {
        if let Ok(exe) = std::env::current_exe() {
            let _ = Command::new(exe)
                .arg("--daemon")
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .process_group(0)
                .spawn();
        }
    }
}

fn connect_daemon() -> Result<Ipc, String> {
    if let Ok(ipc) = Ipc::connect() {
        return Ok(ipc);
    }
    start_daemon();
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(50) {
        sleep(Duration::from_millis(300));
        if let Ok(ipc) = Ipc::connect() {
            return Ok(ipc);
        }
    }
    Err("o servico do MyRGB nao respondeu".into())
}

fn call(app: &AppCtx, req: Value) -> Result<Value, String> {
    let mut guard = app.0.lock().map_err(|e| e.to_string())?;
    if guard.is_none() {
        *guard = Some(connect_daemon()?);
    }
    match guard.as_mut().unwrap().request(&req) {
        Ok(v) => Ok(v),
        Err(_) => {
            // conexao velha (servico reiniciado?): reconecta uma vez
            *guard = Some(connect_daemon()?);
            guard.as_mut().unwrap().request(&req)
        }
    }
}

#[tauri::command]
async fn connect(app: tauri::State<'_, AppCtx>) -> Result<Value, String> {
    call(&app, json!({ "cmd": "get" }))
}

#[tauri::command]
async fn update(app: tauri::State<'_, AppCtx>, cfg: State) -> Result<Value, String> {
    call(&app, json!({ "cmd": "set", "state": cfg }))
}

/// Modo antigo de uma vez so (sem servico): sobe o OpenRGB, aplica a cor fixa e sai.
fn apply_once() -> Result<(), String> {
    let server = hardware::start_server()?;
    let result = (|| {
        let (mut client, ctrls) = hardware::wait_ready()?;
        let ctrls = hardware::prepare(&mut client, ctrls)?;
        let state = State::load();
        for (dev, ctrl) in ctrls.iter().enumerate() {
            let groups: Vec<_> = ctrl.zones.iter().map(|z| hardware::group_of(ctrl, &z.name)).collect();
            if groups.iter().all(Option::is_none) {
                continue;
            }
            let mut colors = Vec::new();
            for (zone, g) in ctrl.zones.iter().zip(&groups) {
                let mut c = g.map(|g| effects::render(state.light(g), 0.0, 0.0)).unwrap_or([0; 3]);
                if hardware::needs_hub_fix(ctrl, &zone.name) {
                    c = hardware::hub_fix(c);
                }
                if hardware::is_gpu_zone(ctrl, &zone.name) {
                    c = hardware::gpu_fix(c);
                }
                colors.extend(std::iter::repeat(c).take(zone.leds as usize));
            }
            client.update_leds(dev as u32, &colors).map_err(|e| e.to_string())?;
            println!("  {}", ctrl.name);
        }
        Ok(())
    })();
    if let Some(s) = server {
        sleep(Duration::from_millis(500));
        hardware::stop_server(s);
    }
    result
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mode = args.get(1).map(String::as_str);
    let result = match mode {
        Some("--daemon") => Some(daemon::run()),
        Some("--apply") => Some(apply_once().map(|_| println!("MyRGB: estado aplicado"))),
        _ => None,
    };
    if let Some(r) = result {
        if let Err(e) = r {
            eprintln!("MyRGB: {e}");
            std::process::exit(1);
        }
        return;
    }

    // WebKitGTK + driver NVIDIA: o renderizador DMA-BUF congela a janela de vez em
    // quando. Desligado, a janela (simples) e desenhada sem esse caminho.
    if std::env::var_os("WEBKIT_DISABLE_DMABUF_RENDERER").is_none() {
        std::env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1");
    }

    // No Wayland o app nao pode escolher nem ler a posicao da propria janela.
    // Pelo XWayland (X11) pode: e o que permite reabrir onde foi fechada.
    if std::env::var_os("GDK_BACKEND").is_none() {
        std::env::set_var("GDK_BACKEND", "x11");
    }

    tauri::Builder::default()
        .manage(AppCtx(Mutex::new(None)))
        .invoke_handler(tauri::generate_handler![connect, update])
        .setup(|app| {
            if let Some(win) = app.get_webview_window("main") {
                restore_position(&win);
                let _ = win.show();
            }
            Ok(())
        })
        .on_window_event(|win, event| {
            if let tauri::WindowEvent::Moved(_) | tauri::WindowEvent::CloseRequested { .. } = event {
                save_position(win);
            }
        })
        .run(tauri::generate_context!())
        .expect("falha ao iniciar o MyRGB");
}

/* ---------- posicao da janela (~/.config/myrgb/window.json) ---------- */

fn window_file() -> std::path::PathBuf {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from(std::env::var("HOME").unwrap_or_default()).join(".config"));
    base.join("myrgb").join("window.json")
}

fn save_position(win: &tauri::Window) {
    if let Ok(p) = win.outer_position() {
        let path = window_file();
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(path, json!({ "x": p.x, "y": p.y }).to_string());
    }
}

/// Volta para a posicao salva, se ela ainda cair dentro de algum monitor
/// (senao fica centralizada, como no tauri.conf.json).
fn restore_position(win: &tauri::WebviewWindow) {
    let Some((x, y)) = std::fs::read_to_string(window_file())
        .ok()
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .and_then(|v| Some((v["x"].as_i64()? as i32, v["y"].as_i64()? as i32)))
    else {
        return;
    };
    let visible = win.available_monitors().unwrap_or_default().iter().any(|m| {
        let (p, s) = (m.position(), m.size());
        // ao menos o canto de cima (barra de titulo) precisa estar numa tela
        x + 100 >= p.x && x + 100 < p.x + s.width as i32 && y >= p.y && y + 40 < p.y + s.height as i32
    });
    if visible {
        let _ = win.set_position(tauri::PhysicalPosition::new(x, y));
    }
}
