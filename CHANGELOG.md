# Novedades de Mixer

Cada sección es una versión. Mixer muestra la de la versión nueva al abrirse
tras actualizar, y `scripts/release.ps1` la publica como notas del release.

## 0.9.1

- Al abrirse, Mixer avisa si hay una versión nueva. Solo mira en GitHub;
  no descarga nada sin tu permiso. Se apaga en Configuración > Acerca de.
- La lista de aplicaciones de cada canal es más corta: primero las que
  están sonando, luego las abiertas, y las demás en "Apagadas", que se
  despliega con un clic.
- Corregido: con Mejorar voz en un micrófono estéreo, WhatsApp (y otras
  apps de llamadas) decía que el micrófono no estaba disponible. Al abrir
  Mixer, acepta el aviso para actualizar los efectos.

## 0.9.0

- Prioridad de dispositivos: ordena las salidas de cada canal (y los
  micrófonos) arrastrando las barritas de la lista. Suena el primero que
  esté conectado; si se desconecta, el siguiente, y vuelve al
  reconectarlo. Un clic en un dispositivo lo pone el primero.
- Si Windows vuelve a registrar tus auriculares o tu micrófono con otro
  código (al actualizarse o al cambiar de puerto USB), Mixer los reconoce
  y conserva sus canales y su lugar en la lista.
- Aviso en pantalla al conectar o desconectar un dispositivo, que dice
  por dónde sigue el sonido. Se apaga en Configuración > Avisos.
- Reparar los efectos: si Windows quita Mejorar voz o Mejorar sonido de
  un dispositivo, Mixer avisa y los vuelve a poner con los mismos
  ajustes. Igual para actualizarlos cuando haya una versión nueva, todo
  con un solo permiso de administrador.
- Copiar ajustes de… en Mejorar voz y Mejorar sonido, para usar los de
  otro dispositivo.
- El icono de Mixer se queda siempre visible junto al reloj. Se cambia en
  Configuración > General.
- Corregido: elegir para un canal un dispositivo desconectado daba error.

## 0.8.0

- Mixer en inglés: en Configuración > General elige el idioma
  (Automático usa el de Windows, Español o English). Se aplica al
  momento en todas las ventanas y en el menú de la bandeja.
- Las novedades de cada versión, desde esta, también en inglés.

## 0.7.1

- El ecualizador de Mejorar sonido nombra las bandas con palabras de
  música: subgraves, graves, cuerpo, medios, definición, presencia,
  brillo y aire, según su frecuencia.

## 0.7.0

- Mejorar sonido: un efecto de Mixer sobre una salida (auriculares,
  altavoces) para todo lo que suena por ella. Ecualizador grande con
  preajustes para escuchar (más graves, voces claras, pasos en juegos,
  música, películas, noche…), Nivelar volumen (modo noche), Subir volumen
  hasta 300 % para lo que suena muy bajo y Protección de oídos con el
  tope que elijas. Un limitador final evita que se distorsione. Con
  medidores y el espectro de lo que suena. Se instala desde
  Configuración > Dispositivos y pide permiso de administrador una vez
  por salida.
- Configuración nueva: más grande y por secciones (General, Micrófono,
  Avisos, Dispositivos y Acerca de). En Dispositivos, cada micrófono y
  salida con su Mejorar voz o Mejorar sonido, y los deshabilitados y
  desconectados juntos en una sección que se despliega. En Acerca de
  puedes volver a ver las novedades.
- Al instalar Mejorar voz, Mixer ya no da por fallida una instalación
  que sí funcionó cuando algo estaba sonando.

## 0.6.0

- Apps a su canal solas: Mixer reconoce juegos (por la carpeta de Steam,
  Epic, Riot, Xbox, GOG, EA, Ubisoft, Rockstar o Amazon), chat,
  navegadores y música/video, y manda las apps nuevas al canal que recibe
  ese tipo. Se elige en el editor de cada canal ("Apps automáticas");
  En juego, Chat y Medios ya vienen configurados. Si una app termina
  donde no quieres, muévela o devuélvela a "Sin asignar": Mixer lo
  recuerda.
- Deshabilitar dispositivos: en las listas de salidas y de micrófonos, la
  X de cada uno lo deshabilita en Windows y pasa al grupo
  "Deshabilitados", donde el check lo vuelve a habilitar.
- Los dispositivos desconectados siguen en la lista, en amarillo y con
  una advertencia. Un canal puede elegirlo y sonará cuando vuelva; la X
  lo olvida.
- El icono de la bandeja muestra el micrófono: insignia verde mientras
  otra app lo usa y roja tachada si está silenciado, también con la
  ventana cerrada.

## 0.5.0

- Mejorar voz: un efecto propio de Mixer sobre tu micrófono, para todas
  las apps (Discord, juegos, grabaciones). Quita el ruido de fondo, corta
  los graves molestos, cierra el micro cuando no hablas, ecualiza, suaviza
  las eses, nivela la voz y evita que sature. Se enciende con un
  interruptor en la columna del micrófono; la tuerca abre su panel.
- Ecualizador grande con puntos que se arrastran, tu voz en vivo encima,
  "Tono rápido" (graves, medios, agudos) y muchos preajustes. Puedes
  guardar los tuyos.
- Medidores de cada mejora, "Detectar mi ruido" para la puerta y "Mantener
  para comparar" para oír la diferencia.
- Instalarlo pide permiso de administrador una sola vez por micrófono
  (es lo único de Mixer que lo pide). Quitarlo deja el micrófono como
  estaba, y desinstalar Mixer también lo quita.
- Los avisos en pantalla ya no se deforman al pasar entre monitores con
  distinta escala, no enseñan un instante el aviso anterior y, mientras
  mantienes el atajo, muestran el estado real del micrófono.

## 0.4.0

- Aviso de volumen: al mover con el dial o las teclas de volumen el canal
  marcado, aparece un aviso con el volumen en grande y el nombre del canal
  debajo (o "Silenciado").
- Nueva sección "Avisos en pantalla" en Configuración: elige dónde salen
  los avisos y activa o desactiva por separado el del micrófono y el del
  volumen.
- En el atajo del micrófono con silenciar/activar, el aviso dura su tiempo
  aunque sueltes la tecla.

## 0.3.0

- Atajo del micrófono: elige una tecla o combinación en Configuración y su
  modo: pulsar para hablar, silenciar/activar o pulsar para silenciar. Con
  un sonido corto opcional y un aviso en pantalla (en la esquina, arriba o
  abajo) que no le quita el foco al juego.
- Mezclador rápido: un clic en el icono de la bandeja abre una ventanita
  con el Maestro y tus canales. Doble clic abre Mixer completo.
- Los botones de añadir canal y de configuración quedan siempre a la
  vista, y unas flechas avisan cuando hay canales fuera de la ventana.
- La configuración se desplaza por dentro, con el título fijo.

## 0.2.1

- Si Mixer no puede leer su configuración, ya no la pierde: antes de usar
  los valores por defecto la guarda aparte como config.json.dañado, para
  poder recuperarla.

## 0.2.0

- Micrófono: nueva columna con tu micrófono de Windows. Puedes
  cambiarlo, subir o bajar su volumen, silenciarlo y activar "Escuchar este
  dispositivo". También muestra su nivel y qué apps lo están usando. Mixer
  nunca graba: abre el micrófono solo para la barra de nivel, solo con su
  ventana enfocada y nunca en audífonos Bluetooth.
- Maestro = volumen de Windows: el Maestro ahora es el volumen de la
  salida predeterminada y se mantiene sincronizado con Windows, las teclas
  de volumen y la bandeja. Tus canales suenan igual que antes.
- Dial a un canal: con la nueva perilla en la cabecera de un canal, el
  dial de tus audífonos o las teclas de volumen mueven ese canal en vez del
  volumen de Windows.
- Configuración: tema claro, iniciar con Windows, iniciar minimizado y
  buscar actualizaciones, también desde la bandeja.
- Nueva barra de título y estas notas al actualizar.

## 0.1.1

- Versión de prueba del actualizador.

## 0.1.0

- Primera versión pública: canales con salida y volumen propios, bandeja,
  inicio con Windows y búsqueda de actualizaciones.
