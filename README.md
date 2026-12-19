# MyRGB

Controle de RGB unificado para Linux, leve e com efeitos sincronizados entre todos os dispositivos do PC.

No Windows eram três programas diferentes (MSI Mystic Light para a placa-mãe e as fans, Corsair iCUE para a memória, Palit para a placa de vídeo), cada um com seus efeitos e sem sincronia entre eles. No Linux, nenhum. O MyRGB junta tudo numa janela só: uma cor ou efeito global para o PC inteiro, ou ajustes separados por grupo, com todos os efeitos andando no mesmo compasso.

<p align="center"><img src="docs/screenshot.png" alt="Interface do MyRGB" width="400"></p>

## Recursos

- **Global e por grupo:** um bloco "Tudo" que vale para o PC inteiro, e cartões para Memória RAM, Gabinete (fans e watercooler), Placa de vídeo e Teclado, cada um com a chave "Seguir global".
- **Efeitos sincronizados:** Fixo, Respirar, Onda de cor, Giro, Piscar, Arco-íris e Onda arco-íris. Todos usam o mesmo relógio, então RAM, GPU, fans e teclado andam juntos, mesmo com efeitos diferentes em cada grupo.
- **Cor, saturação, brilho e velocidade**, com prévia animada do efeito.
- **Inicia com o sistema:** um serviço em segundo plano aplica a última configuração no login, sem abrir janela.
- **Leve:** binário de ~4,5 MB. Com cor fixa o serviço fica parado (0% de CPU); com efeito, ~0,4%. O OpenRGB por trás usa ~30 MB e ~3% de um núcleo.
- **Abre na hora e sem piscar os LEDs:** a janela só conversa com o serviço, que já está com o hardware pronto.
- **Janela de tamanho fixo que reabre onde foi fechada:** a posição fica salva em `~/.config/myrgb/window.json`; o conteúdo rola quando um cartão é aberto.

## Como funciona

```
 Janela MyRGB (Tauri: HTML/CSS/JS)          abre e fecha quando você quiser
        │  JSON por linha, socket Unix $XDG_RUNTIME_DIR/myrgb.sock
 myrgb --daemon (serviço systemd do usuário) estado, efeitos a 25 quadros/s, correções do hardware
        │  protocolo SDK do OpenRGB, 127.0.0.1:6742
 OpenRGB --server (sem interface)           fala com o hardware
        │  USB HID / SMBus (I2C)
 RAM Corsair · placa MSI (fans, cooler, cabo 24 pinos, GPU via ARGB) · teclado USB
```

- **[OpenRGB](https://openrgb.org)** faz a parte difícil: detectar e conversar com cada dispositivo. O MyRGB usa só o servidor dele, sem a interface gráfica.
- **`myrgb --daemon`** mantém o OpenRGB aberto, guarda o estado em `~/.config/myrgb/state.json`, desenha os efeitos por software e aplica as correções específicas do hardware (veja abaixo). Com cor fixa, envia uma vez e dorme até a próxima mudança (só o teclado recebe a cor de novo a cada 1 s).
- **A janela** é um app [Tauri 2](https://tauri.app) com HTML, CSS e JS puros (sem framework e sem etapa de build no frontend). Se o serviço não estiver rodando, ela mesma o inicia.
- O MyRGB dá ao OpenRGB uma configuração própria (`~/.config/myrgb/openrgb`) com só os detectores deste PC ligados: detecção mais rápida, menos threads e nenhum acesso a barramentos de dispositivos que não existem aqui. A configuração do OpenRGB normal não é alterada.

### Estrutura

```
myrgb/
  install.sh               compila, instala e liga o serviço (./install.sh --remove desfaz)
  ui/                      interface: index.html, style.css, app.js
  src-tauri/src/
    main.rs                modos: janela, --daemon e --apply
    daemon.rs              serviço: socket, laço de efeitos, reconexão
    effects.rs             os efeitos (todos em função de tempo e posição do LED)
    hardware.rs            OpenRGB: subir/parar, detecção, mapeamento e correções do hardware
    openrgb.rs             cliente mínimo do protocolo SDK do OpenRGB
    state.rs               configuração salva
poc/
  sdk-test.mjs             teste do protocolo: lista dispositivos e zonas
  zone-test.mjs            pinta as zonas da placa MSI LED a LED (diagnóstico)
docs/screenshot.png
```

## Instalação

Testado no Ubuntu 24.04 (GNOME, Wayland) com OpenRGB 1.1.

### 1. Dependências

```bash
# Bibliotecas do Tauri
sudo apt install build-essential pkg-config libwebkit2gtk-4.1-dev libgtk-3-dev

# Rust (instala só na pasta do usuário)
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal
```

### 2. OpenRGB

Baixe o AppImage do OpenRGB 1.1 em [openrgb.org/releases](https://openrgb.org/releases.html) e salve como `openrgb/OpenRGB_1.1_x86_64.AppImage`:

```bash
mkdir -p openrgb
curl -L -o openrgb/OpenRGB_1.1_x86_64.AppImage \
  https://codeberg.org/OpenRGB/OpenRGB/releases/download/release_1.1/OpenRGB_1.1_x86_64_8e16de2.AppImage
chmod +x openrgb/OpenRGB_1.1_x86_64.AppImage
```

Instale as regras udev, para o OpenRGB acessar USB e I2C sem root:

```bash
sudo ./openrgb/OpenRGB_1.1_x86_64.AppImage --generate-udev-rules /etc/udev/rules.d/60-openrgb.rules
sudo udevadm control --reload-rules && sudo udevadm trigger
```

Abra o OpenRGB uma vez (`./openrgb/OpenRGB_1.1_x86_64.AppImage`) e confira se ele encontra os seus dispositivos. O MyRGB copia a configuração dele na primeira execução.

### 3. Compilar e instalar o MyRGB

```bash
./myrgb/install.sh
```

O script:

- compila o binário (`cargo build --release`);
- instala em `~/.local/bin/myrgb`, com o OpenRGB e o ícone em `~/.local/share/myrgb/`;
- cria o atalho do menu (`~/.local/share/applications/myrgb.desktop`), para abrir pela busca com a tecla Super;
- instala e liga o serviço `~/.config/systemd/user/myrgb.service`, que sobe com a sessão gráfica.

Comandos úteis:

```bash
systemctl --user status myrgb     # ver o serviço
systemctl --user restart myrgb    # reiniciar
journalctl --user -u myrgb -f     # log
./myrgb/install.sh --remove       # desinstalar (mantém a configuração salva)
```

> Nota: `myrgb/src-tauri/.cargo/config.toml` força o uso do `gcc` como linker. Na máquina original, `~/.local/bin/cc` é outro programa. Em máquinas comuns, isso não muda nada.

## Adaptando para o seu PC

A interface, os efeitos e o protocolo são genéricos. O que é específico deste PC está todo em `myrgb/src-tauri/src/hardware.rs`:

| O quê | Onde | Neste PC |
|---|---|---|
| Detectores do OpenRGB usados | `DETECTORS` | `Corsair DRAM`, `Corsair Vengeance RGB DRAM`, `MSI Mystic Light MS_7C56`, `Valkyrie VK99` |
| Zona → grupo da interface | `group_of()` | zonas `DRAM` → RAM; `JRAINBOW1` → GPU; `JRAINBOW2`, `JRGB1`, `ONBOARD` → Gabinete; dispositivo `Valkyrie` → Teclado |
| Quantidade real de LEDs | `ZONE_SIZES` | `JRAINBOW1` = 36 (GPU), `JRAINBOW2` = 12 |
| Correção de sinal do hub | `needs_hub_fix()` / `hub_fix()` | só no `JRAINBOW2` |
| Reenvio da cor ao teclado | `is_keyboard()` (e `KEEPALIVE` em `daemon.rs`) | a cada 1 s |
| Correção de cor da GPU | `is_gpu_zone()` / `gpu_fix()` | só no `JRAINBOW1` |

Passo a passo:

1. **Descubra seus dispositivos e zonas:** com o serviço parado (`systemctl --user stop myrgb`), rode `./openrgb/OpenRGB_1.1_x86_64.AppImage --server` e, em outro terminal, `node poc/sdk-test.mjs`.
2. **Ajuste `DETECTORS`** com os nomes dos detectores dos seus dispositivos (estão em `~/.config/OpenRGB/OpenRGB.json`, em `Detectors`) (a configuração em `~/.config/myrgb/openrgb` é atualizada quando o serviço inicia).
3. **Mapeie as zonas em `group_of()`.** Se não souber o que está em cada conector, pinte cada zona de uma cor (`poc/zone-test.mjs`; ajuste os tamanhos em `sizes` no script) e veja onde a cor aparece.
4. **Meça os LEDs:** pinte blocos de cores (ex.: 12 vermelhos, 12 verdes...) e veja até onde cada aparelho acende. Coloque o resultado em `ZONE_SIZES`. Com o tamanho certo, cada efeito ocupa o aparelho inteiro.
5. Se precisar, mude os nomes e as descrições dos cartões em `GROUPS`, no `myrgb/ui/app.js`.
6. Reinstale com `./myrgb/install.sh`.

## O que descobrimos sobre o hardware

Estes problemas apareceram durante o desenvolvimento e estão corrigidos (ou documentados) no código.

- **A RAM é encontrada em ~1 s e a placa MSI em ~4,5 s.** Esperar "a contagem de dispositivos parar" não bastava: o MyRGB fica pronto quando todos os grupos aparecem (ou após 8 s sem mudança).
- **O hub de fans do gabinete atrasa o sinal.** Depois de bits "1", os primeiros bits "0" do canal seguinte viram "1": vermelho virava roxo claro, verde virava amarelo claro, e só branco e preto ficavam certos. Zerar os 4 bits finais de cada canal (`v & 0xF0`) dá tempo ao hub e as cores ficam corretas, com ~6% a menos de brilho máximo.
- **O hub manda o mesmo sinal para todas as portas.** Fans, cooler e cabo usam os mesmos primeiros endereços; a zona tem o tamanho do maior aparelho (o cabo, com 12).
- **O cabo de 24 pinos (Rise Mode RM-SL-FW-ARGB) é de fibra óptica.** Cada endereço acende uma linha inteira, da placa-mãe até a fonte. Por isso, nele, os efeitos só andam "de lado"; um efeito ao longo do comprimento exigiria um cabo com LEDs em matriz (ex.: Lian Li Strimer).
- **A GPU (Palit RTX 5070 Ti) está ligada no `JRAINBOW1` da placa-mãe** pelo cabo ARGB sync; o OpenRGB não a vê direto. A faixa de luz dela não mistura bem os três pontinhos de cada LED: cores puras ficam iguais de qualquer ângulo, mas misturas (como o branco) mudam com o ângulo. Isso é físico. Uma correção gama só na mistura deixa cores quase puras mais fiéis.
- **O teclado só mostra a cor do PC enquanto a recebe.** Sem reenvio, volta em instantes ao efeito gravado nele; reenviando a cada 1 s, a cor fica firme. As ondas usam a coluna de cada tecla, da esquerda para a direita.
- **O mesmo teclado aparece duas vezes no OpenRGB.** O código USB `05ac:024f` é usado por vários fabricantes, e dois drivers o reconhecem. O do `Valkyrie VK99` tem modo Direct e funciona; o do `Keychron Gaming Keyboard 1` fica desligado.
- **Mais de 60 LEDs por zona no modo Direct apaga a placa MSI inteira**, provavelmente por limite do pacote USB.
- **WebKitGTK com driver NVIDIA** pode congelar a janela; o MyRGB desliga o renderizador DMA-BUF (`WEBKIT_DISABLE_DMABUF_RENDERER=1`).
- **No Wayland, o app não pode escolher a posição da própria janela.** Para reabrir onde foi fechada, a janela roda pelo XWayland (`GDK_BACKEND=x11`).

## Hardware de referência

- Placa-mãe: MSI MPG B550 Gaming Plus (MS-7C56), Mystic Light por USB (`1462:7c56`)
- Memória: 2x Corsair Vengeance RGB Pro SL DDR4 (SMBus)
- Placa de vídeo: Palit RTX 5070 Ti (ARGB pelo `JRAINBOW1`)
- Gabinete: hub ARGB no `JRAINBOW2` com fans, watercooler da CPU e o cabo Rise Mode RM-SL-FW-ARGB
- Teclado: USB com chip SONiX (`05ac:024f`), 102 LEDs
- Sistema: Ubuntu 24.04, kernel 7.0, GNOME no Wayland
