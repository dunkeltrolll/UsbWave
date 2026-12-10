<p align="center">
  <img src="docs/icon.png" alt="UsbWave Logo" width="96" />
</p>

<h1 align="center">UsbWave</h1>

<p align="center">
  Transmita o áudio do PC Windows para o celular Android exclusivamente via USB com baixa latência (Rust + WASAPI + Oboe).
</p>

<p align="center">
  <img src="docs/screenshot.png" alt="Interface do UsbWave conectado" width="420" />
</p>

---

## Recursos

- **Conexão automática por USB Tethering (`Tethering UDP` padrão)**:
  - Detecta o celular via `adb` e o adaptador `Remote NDIS`/`NCM` no Windows.
  - Ativa o adaptador automaticamente se estiver desativado (e restaura ao desconectar/fechar se foi ativado pelo app).
  - Descobre o IP USB do celular automaticamente (`rndis0`/`ncm0` ou gateway do adaptador), instala o APK se necessário e inicia o serviço Android sem interação manual no aparelho.
  - Fallback automático para `ADB TCP` após 10 s caso a Ancoragem USB não esteja ativa, com botão para migrar para `Tethering UDP` assim que o tethering aparecer.
  - Reconexão automática ao desconectar/reconectar o cabo USB e acompanhamento automático de troca de IP.
- **Baixa latência sem compressão**:
  - Áudio PCM cru (`48 kHz`, estéreo, `16-bit s16le`) em pacotes de **2,5 ms** (`400 pkt/s`) — sem latência de codec.
  - Captura **WASAPI loopback** com **MMCSS `"Pro Audio"`**, `THREAD_PRIORITY_TIME_CRITICAL` e `timeBeginPeriod(1)`.
  - Reprodução nativa em C++ via **Oboe (AAudio LowLatency)** com ring buffer SPSC lock-free, **ajuste suave de velocidade (±0,5% a ±1,0%)** para absorver drift sem descartes secos e ocultação de perda (PLC) com fade curto de 2 ms.
  - **Alvo adaptativo** calculado a partir do `p99` real de chegada + `burst` do Oboe (ou ajuste manual em tempo real de `6` a `60 ms`).
- **Telemetria ao vivo**: latência estimada com decomposição (`Cap + Buf + Oboe`), rota de áudio ativa (com aviso fixo para Bluetooth), `burst`/`MMAP` do Oboe, pacotes/s, buffer do celular, underruns, descartes, perdidos e histogramas proporcionais em escala logarítmica (**RX** e **TX**).

---

## Como Funciona

```text
[Windows PC]                                           [Android]
WASAPI Loopback (Pro Audio)
  └─► PCM 48kHz s16le (2,5 ms / 400 pkt/s)
        └─► USB Tethering UDP (RNDIS/NCM) ──────────► Thread de rede nativa (nice -19)
                                                         └─► Ring buffer SPSC lock-free
                                                               └─► Resampler suave (±0,5–1%)
                                                                     └─► Oboe / AAudio LowLatency
```

---

## Requisitos

- **PC:** Windows 10 ou Windows 11 (64-bit)
- **Celular:** Android 8.0+ (API 26+) até Android 16 (API 36)
- **Cabo USB** de dados conectado entre PC e celular
- **Depuração USB** ativada nas *Opções do desenvolvedor* do Android
- **Ancoragem USB (USB Tethering)** ativada para o modo `Tethering UDP` (recomendado)
- **`adb.exe` (Android Platform Tools)** no `PATH` do Windows, em `%LOCALAPPDATA%\Android\Sdk\platform-tools` ou em uma pasta `platform-tools/` ao lado do `UsbWave.exe`

---

## Instalação

### Método recomendado — Instalador Windows

1. Acesse a aba **[Releases](https://github.com/dunkeltrolll/UsbWave/releases)** e baixe **`UsbWave-Setup-1.1.0.exe`**.
2. Execute o instalador e siga o assistente (disponível em 10 idiomas com detecção automática do Windows):
   - Instala `UsbWave.exe`, `UsbWave.apk` e `setup-adapter-privilege.ps1` em `Arquivos de Programas\UsbWave`, com atalhos no Menu Iniciar (e opcionalmente na Área de Trabalho).
   - **Download do `platform-tools` (`adb`):** durante a instalação, o assistente baixa automaticamente o pacote oficial do Google (`dl.google.com/android/repository/platform-tools-latest-windows.zip`) para a pasta do UsbWave (se o `adb` já estiver no `PATH`, a opção já vem desmarcada e pode ser pulada).
   - **Ativação automática do adaptador USB (opcional, marcada por padrão):** configura a tarefa agendada via `setup-adapter-privilege.ps1` para evitar avisos de UAC. Ao desinstalar, a tarefa é removida automaticamente.
   - Na última tela, se o celular já estiver conectado e autorizado, você pode marcar **"Instalar o app no celular agora"** e **"Abrir UsbWave"**.

> **Aviso sobre Windows SmartScreen:** o instalador `UsbWave-Setup-1.1.0.exe` e o `UsbWave.exe` não possuem assinatura digital comercial. Na primeira execução, o SmartScreen pode exibir um alerta — clique em **"Mais informações" → "Executar assim mesmo"**. O `UsbWave.apk` distribuído no Release é assinado com chave de debug.

### Instalação manual (versão portátil)

1. Baixe `UsbWave.exe` e `UsbWave.apk` na aba **[Releases](https://github.com/dunkeltrolll/UsbWave/releases)** e coloque ambos na mesma pasta.
2. *(Opcional)* Se o `adb.exe` não estiver no `PATH` do Windows, baixe o [Android SDK Platform-Tools](https://developer.android.com/tools/releases/platform-tools) e extraia a pasta `platform-tools/` ao lado do `UsbWave.exe`.

---

## Como Usar

1. Conecte o celular ao PC via cabo USB e autorize a **Depuração USB**.
2. No celular, ative **Configurações → Conexões → Roteador Wi-Fi e ancoragem → Ancoragem USB** *(recomendado para menor latência e jitter)*.
3. Abra o `UsbWave.exe` e clique em **Conectar** (ou marque **"Conectar automaticamente ao último dispositivo usado"**).
4. O UsbWave configura a conexão, inicia o serviço em segundo plano no celular e começa a transmitir o áudio do Windows automaticamente.

As configurações ficam salvas em `%APPDATA%\UsbWave\config.json`.

---

## Modos de Transporte

| Modo | Transporte | Jitter típico (`RX p99`) | Quando usar |
| :--- | :--- | :---: | :--- |
| **Tethering UDP** *(padrão)* | Datagramas UDP de 2,5 ms diretos via interface USB RNDIS/NCM | `~11 ms` *(~0,1 ms de rede)* | **Recomendado** — menor latência, sem stalls de TCP |
| **Tethering TCP** | TCP direto (`TCP_NODELAY`) via interface USB RNDIS/NCM | `~12 ms` | Alternativa se preferir garantia de entrega TCP |
| **ADB TCP** *(fallback)* | Túnel `adb reverse tcp:50505` | `~46 – 49 ms` | Fallback automático quando a Ancoragem USB está desligada |

---

## Nota Sobre Latência

Os valores exibidos na interface (`Latência estimada`, ex.: `~37 ms`) são **ESTIMADOS** a partir da soma dos buffers conhecidos pelo software (`captura WASAPI + buffer do app Android + saída Oboe`). Eles **não** são uma medição acústica real ponta a ponta (que também inclui latência interna do driver/DAC de hardware ou, no caso de fones Bluetooth, 100–250 ms extras do codec A2DP).

---

## Aviso Sobre `setup-adapter-privilege.ps1`

O script opcional [server-windows/setup-adapter-privilege.ps1](server-windows/setup-adapter-privilege.ps1) permite que o UsbWave ative/desative o adaptador de rede USB `Remote NDIS`/`NCM` do celular **sem exibir o aviso de Administrador (UAC)** a cada abertura do programa.

- **O que ele faz:** cria duas tarefas agendadas no Windows (`UsbWave_EnableRNDIS` e `UsbWave_DisableRNDIS`) executadas com privilégio `SYSTEM` que rodam exclusivamente `Enable-NetAdapter` / `Disable-NetAdapter` para adaptadores que casam com `Remote NDIS|USB.*NCM|SAMSUNG Mobile USB|Android.*NDIS`.
- **Como executar (uma única vez, como Administrador):**
  ```powershell
  powershell -ExecutionPolicy Bypass -File .\server-windows\setup-adapter-privilege.ps1
  ```
- **Como remover completamente (como Administrador):**
  ```powershell
  schtasks /Delete /F /TN "UsbWave_EnableRNDIS"
  schtasks /Delete /F /TN "UsbWave_DisableRNDIS"
  ```

---

## Compilação do Zero

### Pré-requisitos de build
- **Rust** (`x86_64-pc-windows-msvc`) + Visual Studio Build Tools (C++)
- **JDK 17+**
- **Android SDK** com Platform `android-36`, Build-Tools `36.0.0`, NDK `28.2.13676358` e CMake `3.22.1`

### 1. Servidor Windows (`UsbWave.exe`)
```powershell
cd server-windows
cargo build --release
```
Saída: `server-windows\target\release\usbwave.exe`

### 2. Cliente Android (`app-debug.apk`)
Defina `ANDROID_HOME` (ou crie `client-android/local.properties` com `sdk.dir=...`) e execute:
```powershell
cd client-android
.\gradlew.bat assembleDebug
```
Saída: `client-android\app\build\outputs\apk\debug\app-debug.apk`

---

## Solução de Problemas

- **Saída Bluetooth com atraso alto:** fones/caixas Bluetooth (A2DP) desativam o caminho de baixa latência do Android (`burst` sobe de ~5 ms para ~18–20 ms) e adicionam **100–250 ms** de codec. Use o **alto-falante** do celular ou **fone com fio (P2/USB)** para latência mínima.
- **Ancoragem USB desligada:** o UsbWave tenta ativar via `adb`, mas muitos aparelhos exigem ativação manual nas configurações. Se não ativar em 10 s, o app cai em `ADB TCP` e exibe um botão para trocar para `Tethering UDP` assim que você ligar a Ancoragem USB.
- **Adaptador USB desativado no Windows:** execute `setup-adapter-privilege.ps1` uma vez como Administrador ou ative o adaptador `Remote NDIS` manualmente em *Conexões de Rede*.
- **Picotes no áudio:** confirme que está em `Tethering UDP` (não `ADB TCP`) e que **Alvo adaptativo** está ativado. Se usar tela apagada em sessões longas, ajuste no Android: *Configurações → Aplicativos → AudioShare USB → Bateria → Sem restrições*.

---

## Idiomas

O UsbWave detecta automaticamente o idioma do Windows na primeira abertura (com fallback para **English**) e permite trocar a qualquer momento pelo ícone de **globo** no canto superior direito da janela. Idiomas incluídos:

- Português (Brasil), English, Español, Français, Deutsch, Italiano, Русский, 中文 (简体), 日本語 e 한국어.

> **Aviso sobre traduções:** as traduções (além do português) foram geradas com auxílio de IA e podem conter imprecisões em nomes de menus regionais do Android. Correções e melhorias via **Pull Request** são muito bem-vindas!

### Como adicionar um novo idioma

1. Abra [server-windows/src/i18n.rs](server-windows/src/i18n.rs).
2. Adicione uma nova variante no `enum Lang` e inclua-a em `Lang::ALL`, `Lang::native_name` e `Lang::from_code`.
3. Adicione o bloco de tradução correspondente na função `t(lang, key)` cobrindo todas as chaves de `enum Key`.
4. *(Se o idioma exigir fonte não latina/cirílica)* adicione o fallback de fonte do sistema em [server-windows/src/fonts.rs](server-windows/src/fonts.rs) (carregado de `C:\Windows\Fonts` em tempo de execução, sem embutir fontes no `.exe`).
5. Compile com `cargo build --release` e abra um Pull Request.

---

## Dependências de Terceiros

| Biblioteca | Uso | Licença |
| :--- | :--- | :--- |
| [Oboe](https://github.com/google/oboe) | Engine de áudio C++ de baixa latência (Android) | Apache-2.0 |
| [egui / eframe](https://github.com/emilk/egui) | Interface gráfica desktop (Windows) | MIT / Apache-2.0 |
| [wasapi](https://crates.io/crates/wasapi) | Captura WASAPI loopback (Windows) | MIT |
| [rubato](https://crates.io/crates/rubato) | Resampling de baixa latência quando o mix != 48 kHz | MIT |
| [socket2](https://crates.io/crates/socket2) | Configuração avançada de sockets TCP/UDP | MIT / Apache-2.0 |
| [image](https://crates.io/crates/image) | Decodificação do ícone e avatar PNG | MIT / Apache-2.0 |
| [serde / serde_json](https://crates.io/crates/serde) | Persistência de configurações em JSON | MIT / Apache-2.0 |
| [windows-sys](https://crates.io/crates/windows-sys) | MMCSS `"Pro Audio"`, `timeBeginPeriod`, prioridades Win32 | MIT / Apache-2.0 |
| [winres](https://crates.io/crates/winres) | Embutimento do ícone e metadados no `.exe` Windows | MIT |

---

## Créditos e Licença

- Criado por **dunkeltrolll** (Discord).
- Inspirado no [AudioShare](https://github.com/mkckr0/audio-share) de **mkckr0**.
- Licenciado sob a **Licença MIT** — consulte [LICENSE](LICENSE).
