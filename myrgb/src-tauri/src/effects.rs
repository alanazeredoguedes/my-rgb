//! Efeitos por software. Todos usam o mesmo relogio `t` (segundos desde que o servico
//! subiu), entao RAM, GPU e gabinete ficam sincronizados.
//! `pos` e a posicao do LED dentro da zona, de 0 a 1.

use crate::state::Light;
use std::f32::consts::TAU;

fn lerp(a: f32, b: f32, k: f32) -> f32 {
    a + (b - a) * k
}

fn parse_hex(hex: &str) -> [f32; 3] {
    let h = hex.trim_start_matches('#');
    let c = |i: usize| h.get(i..i + 2).and_then(|s| u8::from_str_radix(s, 16).ok()).unwrap_or(255);
    [c(0) as f32, c(2) as f32, c(4) as f32]
}

/// Matiz em graus -> RGB saturado (0..255).
fn hue(h: f32) -> [f32; 3] {
    let h = h.rem_euclid(360.0) / 60.0;
    let f = |n: f32| {
        let k = (n + h) % 6.0;
        255.0 * (1.0 - (k.min(4.0 - k).clamp(0.0, 1.0)))
    };
    [f(5.0), f(3.0), f(1.0)]
}

fn scale(c: [f32; 3], k: f32) -> [f32; 3] {
    c.map(|v| v * k)
}

pub fn render(light: &Light, t: f32, pos: f32) -> [u8; 3] {
    let s = light.speed.clamp(1, 100) as f32 / 100.0;
    let base = parse_hex(&light.color);
    let c = match light.effect.as_str() {
        // Respirar: acende e apaga devagar (ciclo de 8 s ate 0,8 s).
        "breathing" => {
            let f = lerp(0.125, 1.25, s);
            let k = 0.5 - 0.5 * (TAU * f * t).cos();
            scale(base, 0.04 + 0.96 * k * k)
        }
        // Arco-iris: tudo na mesma cor, passando pelo espectro.
        "rainbow" => hue(t * lerp(10.0, 180.0, s)),
        // Onda arco-iris: o espectro corre ao longo dos LEDs.
        "wave" => hue(360.0 * (pos - t * lerp(0.05, 1.0, s))),
        // Onda de cor: uma faixa da cor escolhida percorre os LEDs.
        "color_wave" => {
            let ph = TAU * (pos - t * lerp(0.05, 1.0, s));
            let k = 0.5 + 0.5 * ph.cos();
            scale(base, 0.08 + 0.92 * k * k * k)
        }
        // Giro: um cometa da cor escolhida dando voltas.
        "spin" => {
            let head = (t * lerp(0.1, 2.0, s)).rem_euclid(1.0);
            let d = (head - pos).rem_euclid(1.0); // distancia atras da cabeca
            let k = (1.0 - d / 0.35).max(0.0);
            scale(base, 0.03 + 0.97 * k * k)
        }
        // Piscar: alterna aceso e apagado.
        "flash" => {
            let f = lerp(0.3, 4.0, s);
            if (t * f).rem_euclid(1.0) < 0.5 { base } else { [0.0; 3] }
        }
        _ => base, // static
    };
    let b = light.brightness.min(100) as f32 / 100.0;
    c.map(|v| (v * b).round().clamp(0.0, 255.0) as u8)
}
