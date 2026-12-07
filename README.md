# Mixer

[English](README.en.md) | **Español**

Mezclador de audio por canales para Windows 11, ligero y sin cuentas: agrupa tus apps en canales (juegos, chat, música...) y controla el volumen, el silencio y la salida de cada canal. Una alternativa sencilla a SteelSeries GG/Sonar.

![Mixer, tema oscuro](docs/screenshots/mixer-dark.png)

![Mixer, tema claro](docs/screenshots/mixer-light.png)

## Funciones

- **Canales** con volumen, silencio y dispositivo de salida propios. Vienen tres de ejemplo (En juego, Chat, Medios); se pueden crear, renombrar, recolorear, reordenar y eliminar.
- **Maestro**: es el volumen y el silencio de Windows de la salida predeterminada. Va a la par con Windows en los dos sentidos: si lo mueves con el dial o las teclas de volumen (sin un canal marcado para el dial), Mixer lo sigue. Los canales que salen por otro dispositivo no cambian con él.
- **Dial de volumen a un canal**: con el botón de perilla de un canal, el dial de tus audífonos o del teclado (las teclas de volumen) mueve ese canal en lugar del volumen de Windows. Otro clic lo devuelve al Maestro.
- **Micrófono**: una columna con el micrófono predeterminado de Windows (se puede cambiar desde ahí), su volumen y silencio, un medidor, "Escuchar este dispositivo" y las apps que lo están usando, que se iluminan mientras reciben voz.
- **Atajo del micrófono**: una tecla o combinación que tú eliges, con tres modos (pulsar para hablar, silenciar/activar y pulsar para silenciar), un sonido corto opcional y un aviso en pantalla que no quita el foco al juego.
- **Avisos en pantalla**: al silenciar o activar el micrófono con el atajo, y al mover con el dial el volumen de un canal (el número grande y el canal debajo). No quitan el foco ni reciben clics; en Configuración se elige dónde salen y cuáles se muestran.
- **Mezclador rápido**: un clic en el icono de la bandeja abre una ventanita junto a ella con el Maestro y los canales (volumen y silencio). Doble clic abre Mixer completo.
- **Arrastrar apps** que están sonando de un canal a otro (o de vuelta a "Sin asignar"). Mixer recuerda el canal de cada app por su ejecutable.
- **Medidores de nivel** por canal, del Maestro y del micrófono (solo mientras la ventana está visible).
- **Icono en la bandeja** con: Abrir Mixer, Mezclador rápido, Silenciar Maestro, Iniciar con Windows, Iniciar minimizado, Configuración..., Buscar actualizaciones..., Restablecer audio de Windows... y Salir.
- **Cerrar la ventana la oculta** en la bandeja; Mixer sigue funcionando. Para cerrarlo del todo: Salir en la bandeja.
- **Tema oscuro y claro**.
- **Actualizaciones firmadas**, solo cuando eliges "Buscar actualizaciones...". No hay comprobaciones automáticas.
- **Recuerda todo** (canales, asignaciones, ajustes, tamaño y posición de la ventana) en `config.json`, con copia de seguridad automática.
- Una sola instancia: abrir Mixer otra vez muestra la ventana existente.

## Instalación

1. Descarga `Mixer_<versión>_x64-setup.exe` de [GitHub Releases](https://github.com/blazzito/mixer/releases/latest).
2. Ejecútalo. Se instala solo para tu usuario y no pide permisos de administrador.

El instalador no está firmado con un certificado de código, así que Windows SmartScreen puede mostrar un aviso. Para continuar: **Más información → Ejecutar de todas formas**.

Por defecto, Mixer se inicia con Windows y arranca minimizado en la bandeja; ambas opciones se cambian desde la bandeja o desde Configuración.

**Requisitos:** Windows 11 de 64 bits. La ventana usa el efecto Mica, que solo existe en Windows 11.

## Privacidad y seguridad

- **Sin telemetría** ni cuentas.
- **Sin red**, salvo cuando eliges "Buscar actualizaciones...": entonces lee `latest.json` del último release en GitHub y, si aceptas actualizar, descarga el instalador. El actualizador verifica la firma del instalador con la clave pública incluida en la app antes de ejecutarlo.
- **Qué escribe en tu equipo:**
  - `%APPDATA%\Mixer\` (`config.json`, su copia `config.json.bak` y los registros en `logs\`, como máximo 5 archivos de 1 MB). Si un archivo no se puede leer, se aparta como `<nombre>.dañado` en vez de borrarse. La versión de desarrollo usa `%APPDATA%\Mixer-dev\`.
  - El valor `Mixer` en `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` (Iniciar con Windows). Al desactivar la opción también se borra su entrada en `...\Explorer\StartupApproved\Run`. El desinstalador quita ambos.
  - Nunca escribe en `HKLM`.
- **Sin administrador, drivers ni servicios.** No instala dispositivos de audio virtuales.
- **No se mete en otros procesos:** no inyecta código ni lee su memoria. De cada app solo consulta la ruta de su ejecutable (con `PROCESS_QUERY_LIMITED_INFORMATION`) para mostrar su nombre e icono.
- **No graba audio.** Los medidores leen solo el nivel de pico que publica Windows.
- **Solo las teclas de volumen.** Para que el dial mueva un canal, Mixer registra subir, bajar y silenciar volumen como atajos de Windows (`RegisterHotKey`) solo mientras hay un canal marcado. Windows le avisa únicamente de esas tres teclas: Mixer no ve ninguna otra. Está en [`src-tauri/src/audio/volume_keys.rs`](src-tauri/src/audio/volume_keys.rs).
- **Atajo del micrófono sin ver tu teclado.** El atajo que eliges se registra con `RegisterHotKey`: Windows le avisa solo de esa combinación. Para saber cuándo la sueltas (en los modos de mantener pulsado), mientras está pulsada Mixer consulta el estado de esa tecla y de ninguna otra. Está en [`src-tauri/src/audio/mic_hotkey.rs`](src-tauri/src/audio/mic_hotkey.rs).
- **Micrófono abierto sin leer el audio.** Windows solo calcula el nivel de un micrófono mientras alguien lo tiene abierto. Por eso, mientras la ventana de Mixer está enfocada, Mixer lo abre sin pedir nunca las muestras de audio: no puede oír, grabar ni guardar nada. Windows muestra entonces el ícono de "micrófono en uso". Los micrófonos que Windows identifica como Bluetooth no se abren, porque eso pasaría los audífonos al modo llamada.
- **Interfaz no documentada:** para enviar cada app a una salida, Mixer usa `IAudioPolicyConfigFactory`, una interfaz no documentada de Windows. Es el mismo enfoque que usan otras herramientas de código abierto, como EarTrumpet. Todo su uso está aislado en [`src-tauri/src/audio/policy.rs`](src-tauri/src/audio/policy.rs). Para cambiar el micrófono predeterminado y "Escuchar este dispositivo" usa otra, `IPolicyConfig` (la del panel de Sonido de Windows), aislada en [`src-tauri/src/audio/device_policy.rs`](src-tauri/src/audio/device_policy.rs).
- La interfaz web de la app no tiene acceso a archivos, shell, red ni para abrir enlaces: solo a los comandos propios de Mixer ([`capabilities/default.json`](src-tauri/capabilities/default.json)).

## Cómo funciona

Windows recuerda, para cada app, en qué dispositivo de salida debe sonar y con qué volumen. Mixer no procesa el audio: cuando una app está en un canal, le asigna como salida el dispositivo del canal y pone el volumen de su sesión de audio en el del canal (0 si está en silencio). El Maestro es el volumen de Windows de la salida predeterminada, que Windows aplica encima. Al devolver una app a "Sin asignar", vuelve al dispositivo predeterminado y al 100 %.

Si algo queda raro, **Restablecer audio de Windows...** devuelve todas las apps a la salida predeterminada de Windows.

## Para mejorar tu micrófono

Mixer no procesa el audio, así que no puede quitar ruido ni ecualizar el micrófono: para eso hace falta un filtro instalado en el sistema, y eso pide permisos de administrador. Si lo quieres, estas herramientas libres funcionan junto a Mixer sin problema:

- [Equalizer APO](https://sourceforge.net/projects/equalizerapo/): un ecualizador para todo el sistema que también se aplica a micrófonos. Al instalarlo eliges en qué dispositivos actúa (y se reinicia el equipo).
- [Peace](https://sourceforge.net/projects/peace-equalizer-apo-extension/): una interfaz gráfica para Equalizer APO, con preajustes y ecualizador visual.
- [noise-suppression-for-voice](https://github.com/werman/noise-suppression-for-voice): supresión de ruido con RNNoise. Se carga como plugin VST dentro de Equalizer APO sobre el micrófono; su página explica cómo.

Se instalan por separado y son proyectos de otros autores (con licencias GPL o similares); Mixer no los incluye ni los controla. Lo que configures en ellos se aplica al micrófono de Windows y Mixer sigue viendo y manejando ese mismo micrófono.

## Compilar desde el código

Requisitos:

- [Node.js](https://nodejs.org/) (LTS)
- [Rust](https://rustup.rs/) estable con el toolchain MSVC (`x86_64-pc-windows-msvc`) y las Build Tools de Visual Studio (C++)
- WebView2

```powershell
npm ci
npm run tauri dev      # desarrollo
npm run tauri build    # instalador en src-tauri\target\release\bundle\nsis\
```

Comprobaciones:

```powershell
npm run check

cd src-tauri
cargo clippy --all-targets -- -D warnings
cargo test
cargo audit            # cargo install cargo-audit
cargo deny check       # cargo install cargo-deny
```

## Publicar una versión (mantenedor)

1. Sube la versión en `src-tauri/tauri.conf.json`, `src-tauri/Cargo.toml` y `package.json` (las tres iguales).
2. Haz commit y push a `main`.
3. Ejecuta:

   ```powershell
   powershell -ExecutionPolicy Bypass -File .\scripts\release.ps1 -Notes "Qué cambió"
   ```

El script compila el instalador, lo firma, genera `latest.json` y crea el release `v<versión>` en GitHub. La clave de firma vive fuera del repositorio (`%USERPROFILE%\.tauri\mixer.key`) y nunca entra en git.

## Licencia

MIT.
