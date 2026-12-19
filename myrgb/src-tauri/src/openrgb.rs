//! Cliente minimo do protocolo SDK do OpenRGB (TCP, localhost:6742).
//! Implementa so o que o MyRGB usa: listar dispositivos/zonas, modo direct e cor por zona.

use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::Duration;

pub const PORT: u16 = 6742;
const CLIENT_PROTOCOL: u32 = 5;

const REQUEST_CONTROLLER_COUNT: u32 = 0;
const REQUEST_CONTROLLER_DATA: u32 = 1;
const REQUEST_PROTOCOL_VERSION: u32 = 40;
const SET_CLIENT_NAME: u32 = 50;
const RGBCONTROLLER_RESIZEZONE: u32 = 1000;
const RGBCONTROLLER_UPDATELEDS: u32 = 1050;
const RGBCONTROLLER_SETCUSTOMMODE: u32 = 1100;

#[derive(Debug, Clone)]
pub struct Zone {
    pub name: String,
    pub leds: u32,
    /// Posicao horizontal (0 a 1) de cada LED, quando a zona tem mapa (teclado).
    pub columns: Option<Vec<f32>>,
}

impl Zone {
    /// Onde o LED fica no efeito: a coluna da tecla ou, sem mapa, a ordem na fila.
    pub fn pos(&self, i: usize) -> f32 {
        match self.columns.as_ref().and_then(|c| c.get(i)) {
            Some(p) => *p,
            None if self.leds > 1 => i as f32 / self.leds as f32,
            None => 0.0,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Controller {
    pub name: String,
    pub zones: Vec<Zone>,
}

pub struct Client {
    sock: TcpStream,
    proto: u32,
}

fn bad<T>(msg: &str) -> io::Result<T> {
    Err(io::Error::new(io::ErrorKind::InvalidData, msg.to_string()))
}

impl Client {
    pub fn connect() -> io::Result<Self> {
        let addr: SocketAddr = ([127, 0, 0, 1], PORT).into();
        let sock = TcpStream::connect_timeout(&addr, Duration::from_millis(500))?;
        sock.set_read_timeout(Some(Duration::from_secs(10)))?;
        sock.set_nodelay(true)?;
        let mut c = Client { sock, proto: 0 };
        c.send(REQUEST_PROTOCOL_VERSION, 0, &CLIENT_PROTOCOL.to_le_bytes())?;
        let d = c.recv(REQUEST_PROTOCOL_VERSION)?;
        if d.len() < 4 {
            return bad("resposta de versao invalida");
        }
        c.proto = CLIENT_PROTOCOL.min(u32::from_le_bytes([d[0], d[1], d[2], d[3]]));
        c.send(SET_CLIENT_NAME, 0, b"MyRGB\0")?;
        Ok(c)
    }

    fn send(&mut self, id: u32, dev: u32, data: &[u8]) -> io::Result<()> {
        let mut p = Vec::with_capacity(16 + data.len());
        p.extend_from_slice(b"ORGB");
        p.extend_from_slice(&dev.to_le_bytes());
        p.extend_from_slice(&id.to_le_bytes());
        p.extend_from_slice(&(data.len() as u32).to_le_bytes());
        p.extend_from_slice(data);
        self.sock.write_all(&p)
    }

    /// Le pacotes ate chegar o id esperado (o servidor pode mandar avisos no meio).
    fn recv(&mut self, want: u32) -> io::Result<Vec<u8>> {
        loop {
            let mut h = [0u8; 16];
            self.sock.read_exact(&mut h)?;
            if &h[0..4] != b"ORGB" {
                return bad("cabecalho invalido");
            }
            let id = u32::from_le_bytes([h[8], h[9], h[10], h[11]]);
            let size = u32::from_le_bytes([h[12], h[13], h[14], h[15]]) as usize;
            let mut d = vec![0u8; size];
            self.sock.read_exact(&mut d)?;
            if id == want {
                return Ok(d);
            }
        }
    }

    pub fn count(&mut self) -> io::Result<u32> {
        self.send(REQUEST_CONTROLLER_COUNT, 0, &[])?;
        let d = self.recv(REQUEST_CONTROLLER_COUNT)?;
        if d.len() < 4 {
            return bad("resposta de contagem invalida");
        }
        Ok(u32::from_le_bytes([d[0], d[1], d[2], d[3]]))
    }

    pub fn controllers(&mut self) -> io::Result<Vec<Controller>> {
        let n = self.count()?;
        let mut v = Vec::with_capacity(n as usize);
        for i in 0..n {
            self.send(REQUEST_CONTROLLER_DATA, i, &self.proto.to_le_bytes())?;
            let d = self.recv(REQUEST_CONTROLLER_DATA)?;
            v.push(parse_controller(&d, self.proto)?);
        }
        Ok(v)
    }

    /// Coloca o dispositivo no modo Direct (cor controlada por software).
    pub fn set_custom_mode(&mut self, dev: u32) -> io::Result<()> {
        self.send(RGBCONTROLLER_SETCUSTOMMODE, dev, &[])
    }

    /// Muda a quantidade de LEDs de uma zona redimensionavel (ex.: JRAINBOW).
    pub fn resize_zone(&mut self, dev: u32, zone: u32, size: u32) -> io::Result<()> {
        let mut d = Vec::with_capacity(8);
        d.extend_from_slice(&zone.to_le_bytes());
        d.extend_from_slice(&size.to_le_bytes());
        self.send(RGBCONTROLLER_RESIZEZONE, dev, &d)
    }

    /// Envia a cor de todos os LEDs do dispositivo de uma vez (na ordem das zonas).
    /// Usado no lugar de UPDATEZONELEDS porque o driver da MSI so manda para o
    /// hardware quando o dispositivo inteiro e atualizado.
    pub fn update_leds(&mut self, dev: u32, colors: &[[u8; 3]]) -> io::Result<()> {
        let size = 4 + 2 + 4 * colors.len();
        let mut d = Vec::with_capacity(size);
        d.extend_from_slice(&(size as u32).to_le_bytes());
        d.extend_from_slice(&(colors.len() as u16).to_le_bytes());
        for c in colors {
            d.extend_from_slice(&[c[0], c[1], c[2], 0]);
        }
        self.send(RGBCONTROLLER_UPDATELEDS, dev, &d)
    }
}

struct Reader<'a> {
    d: &'a [u8],
    o: usize,
}

impl Reader<'_> {
    fn skip(&mut self, n: usize) -> io::Result<()> {
        if self.o + n > self.d.len() {
            return bad("dados do dispositivo truncados");
        }
        self.o += n;
        Ok(())
    }
    fn u16(&mut self) -> io::Result<u16> {
        let o = self.o;
        self.skip(2)?;
        Ok(u16::from_le_bytes([self.d[o], self.d[o + 1]]))
    }
    fn u32(&mut self) -> io::Result<u32> {
        let o = self.o;
        self.skip(4)?;
        Ok(u32::from_le_bytes([self.d[o], self.d[o + 1], self.d[o + 2], self.d[o + 3]]))
    }
    /// String do protocolo: u16 com o tamanho (inclui o \0) e os bytes.
    fn string(&mut self) -> io::Result<String> {
        let n = self.u16()? as usize;
        let o = self.o;
        self.skip(n)?;
        let end = if n > 0 { o + n - 1 } else { o };
        Ok(String::from_utf8_lossy(&self.d[o..end]).into_owned())
    }
}

fn parse_controller(d: &[u8], proto: u32) -> io::Result<Controller> {
    let mut r = Reader { d, o: 0 };
    r.skip(4)?; // tamanho
    r.skip(4)?; // tipo
    let name = r.string()?;
    if proto >= 1 {
        r.string()?; // vendor
    }
    for _ in 0..4 {
        r.string()?; // description, version, serial, location
    }
    let num_modes = r.u16()?;
    r.skip(4)?; // modo ativo
    for _ in 0..num_modes {
        r.string()?; // nome
        r.skip(8)?; // value, flags
        r.skip(8)?; // speed min/max
        if proto >= 3 {
            r.skip(8)?; // brightness min/max
        }
        r.skip(8)?; // colors min/max
        r.skip(4)?; // speed
        if proto >= 3 {
            r.skip(4)?; // brightness
        }
        r.skip(8)?; // direction, color_mode
        let nc = r.u16()? as usize;
        r.skip(nc * 4)?;
    }
    let num_zones = r.u16()?;
    let mut zones = Vec::with_capacity(num_zones as usize);
    for _ in 0..num_zones {
        let zname = r.string()?;
        r.skip(4)?; // tipo
        r.skip(8)?; // leds min/max
        let leds = r.u32()?;
        let matrix_len = r.u16()? as usize;
        let columns = if matrix_len >= 8 {
            let end = r.o + matrix_len;
            let (h, w) = (r.u32()?, r.u32()?);
            let mut cols = vec![0.0; leds as usize];
            for cell in 0..(matrix_len - 8) / 4 {
                let led = r.u32()? as usize; // 0xFFFFFFFF = sem tecla
                if h > 0 && w > 0 && led < cols.len() {
                    cols[led] = (cell as u32 % w) as f32 / w as f32;
                }
            }
            r.o = end;
            Some(cols)
        } else {
            r.skip(matrix_len)?;
            None
        };
        if proto >= 4 {
            let segs = r.u16()?;
            for _ in 0..segs {
                r.string()?;
                r.skip(12)?; // tipo, inicio, quantidade
            }
        }
        if proto >= 5 {
            r.skip(4)?; // flags da zona
        }
        zones.push(Zone { name: zname, leds, columns });
    }
    Ok(Controller { name, zones })
}
