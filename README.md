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
- **Avisos en pantalla**: al silenciar o activar el micrófono con el atajo, y al mover con el dial el volumen de un canal (el número grande y el canal debajo) y al conectar o desconectar un dispositivo (dice por dónde sigue el sonido). No quitan el foco ni reciben clics; en Configuración se elige dónde salen y cuáles se muestran.
- **Mejorar sonido**: un efecto propio de Mixer sobre una salida (auriculares, altavoces) para todo lo que suena por ella: ecualizador grande con preajustes, nivelar volumen (modo noche), subir volumen hasta 300 % y protección de oídos con el tope que elijas, con medidores. Ver [Mejorar sonido](#mejorar-sonido).
- **Configuración por secciones**: General, Micrófono, Avisos, Dispositivos (cada micrófono y salida con su estado, Mejorar voz o Mejorar sonido, y los deshabilitados o desconectados) y Acerca de.
- **Mejorar voz**: un efecto propio de Mixer sobre tu micrófono, para todas las apps. Quita ruido de fondo, filtra graves, cierra el micro cuando no hablas (puerta), ecualiza (editor grande con preajustes y tu voz en vivo), suaviza las eses, nivela la voz y la limita para que no sature. Ajustes por micrófono, preajustes propios y medidores de cada mejora. Ver [Mejorar voz](#mejorar-voz).
- **Mezclador rápido**: un clic en el icono de la bandeja abre una ventanita junto a ella con el Maestro y los canales (volumen y silencio). Doble clic abre Mixer completo.
- **Prioridad de dispositivos**: cada canal tiene su lista de salidas ordenada y suena la primera que esté conectada; si se desconecta, pasa a la siguiente, y vuelve al reconectarla. Se ordena arrastrando las barritas de cada fila (o con las flechas del teclado); un clic en un dispositivo lo pone el primero. Los micrófonos funcionan igual, con una sola lista.
- **Reconoce tus dispositivos**: si Windows vuelve a registrar unos auriculares o un micrófono con otro código (tras una actualización, o en otro puerto USB), Mixer sabe que son los mismos y conserva sus canales y su lugar en la lista. Si hay dos iguales y no puede distinguirlos, no cambia nada.
- **Deshabilitar dispositivos** desde las listas de salidas y de micrófonos: la X lo deshabilita en Windows (como el panel de Sonido) y pasa al grupo "Deshabilitados", donde el ✓ lo vuelve a habilitar.
- **Dispositivos desconectados a la vista**: Mixer recuerda las salidas y micrófonos que ha visto. Si uno se desconecta, sigue en su lugar de la lista, en amarillo y con una advertencia, y se vuelve a usar al conectarlo; su X lo olvida.
- **Apps a su canal solas**: Mixer reconoce juegos (por la carpeta de Steam, Epic, Riot, Xbox, GOG, EA, Ubisoft, Rockstar o Amazon), chat, navegadores y música/video, y manda las apps nuevas al canal que recibe ese tipo (se elige en el editor de cada canal, "Apps automáticas"). Si mueves una app a mano, manda tu elección.
- **Arrastrar apps** que están sonando de un canal a otro (o de vuelta a "Sin asignar"). Mixer recuerda el canal de cada app por su ejecutable.
- **Medidores de nivel** por canal, del Maestro y del micrófono (solo mientras la ventana está visible).
- **Icono siempre visible** junto al reloj, en vez de dentro de la flecha de la bandeja. Mixer lo activa una vez; se cambia en Configuración > General o desde Windows.
- **Icono en la bandeja** que muestra el micrófono: insignia verde mientras otra app lo usa y roja tachada si está silenciado (con el Maestro silenciado, el icono sale tachado). Su menú tiene: Abrir Mixer, Mezclador rápido, Silenciar Maestro, Iniciar con Windows, Iniciar minimizado, Configuración..., Buscar actualizaciones..., Restablecer audio de Windows... y Salir.
- **Cerrar la ventana la oculta** en la bandeja; Mixer sigue funcionando. Para cerrarlo del todo: Salir en la bandeja.
- **Tema oscuro y claro**.
- **Español e inglés**: por defecto, el idioma de Windows; se cambia en Configuración > General.
- **Actualizaciones firmadas**: al abrirse, Mixer mira en GitHub si hay una versión nueva y te avisa (se apaga en Configuración > Acerca de). Solo descarga e instala si tú lo aceptas.
- **Recuerda todo** (canales, asignaciones, ajustes, tamaño y posición de la ventana) en `config.json`, con copia de seguridad automática.
- Una sola instancia: abrir Mixer otra vez muestra la ventana existente.

## Instalación

1. Descarga `Mixer_<versión>_x64-setup.exe` de [GitHub Releases](https://github.com/blazzito/mixer/releases/latest).
2. Ejecútalo. Se instala solo para tu usuario y no pide permisos de administrador (solo los piden Mejorar voz y Mejorar sonido, al instalarlos en un micrófono o una salida).

El instalador no está firmado con un certificado de código, así que Windows SmartScreen puede mostrar un aviso. Para continuar: **Más información → Ejecutar de todas formas**.

Por defecto, Mixer se inicia con Windows y arranca minimizado en la bandeja; ambas opciones se cambian desde la bandeja o desde Configuración.

**Requisitos:** Windows 11 de 64 bits. La ventana usa el efecto Mica, que solo existe en Windows 11.

## Privacidad y seguridad

- **Sin telemetría** ni cuentas.
- **Sin red**, salvo para las actualizaciones: al abrirse (se apaga en Configuración > Acerca de) y cuando eliges "Buscar actualizaciones...", lee `latest.json` del último release en GitHub. No envía datos tuyos; GitHub ve tu dirección IP, como en cualquier visita. Solo si aceptas actualizar descarga el instalador. El actualizador verifica la firma del instalador con la clave pública incluida en la app antes de ejecutarlo.
- **Qué escribe en tu equipo:**
  - `%APPDATA%\Mixer\` (`config.json`, su copia `config.json.bak` y los registros en `logs\`, como máximo 5 archivos de 1 MB). Si un archivo no se puede leer, se aparta como `<nombre>.dañado` en vez de borrarse. La versión de desarrollo usa `%APPDATA%\Mixer-dev\`.
  - El valor `Mixer` en `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` (Iniciar con Windows). Al desactivar la opción también se borra su entrada en `...\Explorer\StartupApproved\Run`. El desinstalador quita ambos.
  - El valor `IsPromoted` de la entrada de Mixer en `HKCU\Control Panel\NotifyIconSettings` (icono siempre visible junto al reloj): es lo mismo que cambia Configuración de Windows > Barra de tareas. No toca las de otras apps.
  - Con Mejorar voz o Mejorar sonido: los ajustes de cada micrófono en `HKLM\SOFTWARE\Mixer\Voz\Micros\{micrófono}` y de cada salida en `HKLM\SOFTWARE\Mixer\Sonido\Salidas\{salida}` (su instalador deja que tu usuario los cambie). Lo demás lo escribe solo ese instalador; ver [Mejorar voz](#mejorar-voz).
- **Sin administrador, drivers ni servicios.** La única excepción es instalar, actualizar, reparar o quitar Mejorar voz o Mejorar sonido, que pide permiso con el aviso de Windows (UAC) cada vez. No instala dispositivos de audio virtuales.
- **No se mete en otros procesos:** no inyecta código ni lee su memoria. De cada app solo consulta la ruta de su ejecutable (con `PROCESS_QUERY_LIMITED_INFORMATION`) para mostrar su nombre e icono.
- **No graba audio.** Los medidores leen solo el nivel de pico que publica Windows. Mejorar voz y Mejorar sonido procesan el audio al vuelo dentro del audio de Windows, sin guardarlo; a Mixer solo le pasan niveles y un espectro de 64 bandas para los medidores, y solo mientras miras su panel.
- **Solo las teclas de volumen.** Para que el dial mueva un canal, Mixer registra subir, bajar y silenciar volumen como atajos de Windows (`RegisterHotKey`) solo mientras hay un canal marcado. Windows le avisa únicamente de esas tres teclas: Mixer no ve ninguna otra. Está en [`src-tauri/src/audio/volume_keys.rs`](src-tauri/src/audio/volume_keys.rs).
- **Atajo del micrófono sin ver tu teclado.** El atajo que eliges se registra con `RegisterHotKey`: Windows le avisa solo de esa combinación. Para saber cuándo la sueltas (en los modos de mantener pulsado), mientras está pulsada Mixer consulta el estado de esa tecla y de ninguna otra. Está en [`src-tauri/src/audio/mic_hotkey.rs`](src-tauri/src/audio/mic_hotkey.rs).
- **Micrófono abierto sin leer el audio.** Windows solo calcula el nivel de un micrófono mientras alguien lo tiene abierto. Por eso, mientras la ventana de Mixer está enfocada, Mixer lo abre sin pedir nunca las muestras de audio: no puede oír, grabar ni guardar nada. Windows muestra entonces el ícono de "micrófono en uso". Los micrófonos que Windows identifica como Bluetooth no se abren, porque eso pasaría los audífonos al modo llamada.
- **Interfaz no documentada:** para enviar cada app a una salida, Mixer usa `IAudioPolicyConfigFactory`, una interfaz no documentada de Windows. Es el mismo enfoque que usan otras herramientas de código abierto, como EarTrumpet. Todo su uso está aislado en [`src-tauri/src/audio/policy.rs`](src-tauri/src/audio/policy.rs). Para cambiar el micrófono predeterminado, "Escuchar este dispositivo" y habilitar o deshabilitar dispositivos usa otra, `IPolicyConfig` (la del panel de Sonido de Windows), aislada en [`src-tauri/src/audio/device_policy.rs`](src-tauri/src/audio/device_policy.rs).
- La interfaz web de la app no tiene acceso a archivos, shell, red ni para abrir enlaces: solo a los comandos propios de Mixer ([`capabilities/default.json`](src-tauri/capabilities/default.json)).

## Cómo funciona

Windows recuerda, para cada app, en qué dispositivo de salida debe sonar y con qué volumen. Mixer no procesa el audio: cuando una app está en un canal, le asigna como salida el dispositivo del canal y pone el volumen de su sesión de audio en el del canal (0 si está en silencio). El Maestro es el volumen de Windows de la salida predeterminada, que Windows aplica encima. Al devolver una app a "Sin asignar", vuelve al dispositivo predeterminado y al 100 %.

Si algo queda raro, **Restablecer audio de Windows...** devuelve todas las apps a la salida predeterminada de Windows.

## Mejorar voz

Mejorar voz es un efecto de audio de Windows (un APO) hecho por Mixer, que se instala en el micrófono real: lo que dices sale ya mejorado hacia cualquier app, sin micrófono virtual. Los bloques van en este orden: filtro de graves, supresión de ruido ([nnnoiseless](https://github.com/jneem/nnnoiseless), RNNoise en Rust), puerta, ecualizador, de-esser, nivelador, ganancia y un limitador fijo.

![Panel de Mejorar voz](docs/screenshots/mejorar-voz.png)

![Ecualizador de Mejorar voz](docs/screenshots/ecualizador.png)

Para que Windows lo cargue hace falta escribir en zonas del sistema, así que **instalarlo en un micrófono pide permiso de administrador**. Lo hace un ayudante aparte (`mixer-voz-setup.exe`); Mixer en sí sigue sin ser administrador. El ayudante solo toca:

- `%ProgramFiles%\Mixer\Voz\`: la DLL del efecto, en una carpeta que solo pueden cambiar los administradores.
- El registro del efecto en `HKLM\SOFTWARE\Classes` (su CLSID y `AudioEngine\AudioProcessingObjects`).
- Unos valores de efectos del micrófono elegido (`FxProperties`), con copia de lo que había en `HKLM\SOFTWARE\Mixer\Voz\Respaldo`. Si Windows no carga el efecto de otro modo, también quita la mejora de Windows elegida (como Voice Clarity) o enciende las mejoras de audio si estaban apagadas; Mixer avisa antes.
- `HKLM\SOFTWARE\Mixer\Voz\Micros`: los ajustes de cada micrófono.

Después reinicia el servicio de audio de Windows (el sonido se corta unos segundos). Mixer comprueba la huella SHA-256 del ayudante antes de ejecutarlo.

**Quitarlo** (en el panel, "Quitar de este micrófono") deja el micrófono exactamente como estaba, con la copia guardada. **Desinstalar Mixer** también lo quita de todos los micrófonos, con el mismo permiso.

Límites: no hace cancelación de eco, no se aplica a apps que abren el micrófono en modo exclusivo o sin efectos, y es el mismo efecto para todas las apps.

## Mejorar sonido

Lo mismo que Mejorar voz, pero sobre una salida: un efecto de audio de Windows de Mixer que procesa todo lo que suena por esos auriculares o altavoces, ya mezclado. Los bloques van en este orden: ecualizador, nivelar volumen, subir volumen (hasta 300 %) y un limitador final, que con la protección de oídos usa el tope que elijas. Con todo apagado, el sonido sale exactamente como entró.

![Panel de Mejorar sonido](docs/screenshots/mejorar-sonido.png)

![Ecualizador de Mejorar sonido, con lo que suena ahora](docs/screenshots/ecualizador-sonido.png)

Se instala desde **Configuración > Dispositivos**, donde cada micrófono y salida tiene su tarjeta:

![Configuración, sección Dispositivos](docs/screenshots/dispositivos.png)

Usa el mismo ayudante y el mismo permiso de administrador que Mejorar voz. Va en el hueco de "efecto de punto final" de la salida, que suele estar libre: no toca los efectos del fabricante ni las mejoras de Windows (si ese hueco ya lo usa otro programa, no se cambia nada). El ayudante guarda copia de lo que cambia en `HKLM\SOFTWARE\Mixer\Sonido\Respaldo`, y los ajustes de cada salida van en `HKLM\SOFTWARE\Mixer\Sonido\Salidas`. **Quitarlo** deja la salida como estaba, y **desinstalar Mixer** también lo quita.

Límites: es por salida, no por app (todo lo que suena por esa salida pasa por el mismo efecto), y los juegos que usan la salida en modo exclusivo suenan sin él.

## Actualizar, reparar y copiar ajustes

- **Reparar**: si Windows o un driver quita Mejorar voz o Mejorar sonido de un dispositivo, o lo vuelve a registrar con otro código, Mixer avisa y los vuelve a poner con los mismos ajustes.
- **Actualizar**: si una versión nueva de Mixer trae un efecto nuevo, el mismo aviso ofrece actualizar el instalado. Si Windows no carga el nuevo, vuelve el de antes.
- Todo se hace con un solo permiso de administrador. El aviso se puede descartar; mientras haga falta, sigue en **Configuración > Dispositivos**.
- **Copiar ajustes de…**, en los dos paneles, trae los ajustes de otro micrófono o de otra salida que tenga el efecto. Se puede deshacer.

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

cd ..\voz             # lo mismo en voz
cargo clippy --all-targets -- -D warnings
cargo test
cargo audit
cargo deny check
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
