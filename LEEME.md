# RustyMedia 2.5.0 para Windows x64

El ejecutable de Rust contiene la biblioteca, la ventana de visualización y los controles. Cada archivo se abre en un proceso de RustyMedia que carga libmpv desde la carpeta de instalación. No hace falta instalar RustyFiles, FFplay ni otro reproductor. Conserva juntos RustyMedia.exe y libmpv-2.dll. La versión probada utiliza Windows 11 con los controladores gráficos instalados, incluido el cargador Vulkan del sistema.

## Uso

- Haz doble clic sobre la foto para recuperar el encuadre de apertura y centrarla. La pantalla completa sigue disponible con F11 y el botón superior.
- El visor prepara hasta dos fotos locales adyacentes (anterior y siguiente) después de mostrar la actual. Solo registra la foto que se muestra. La primera ventana aparece al tener listo el contenido o un error.

- En el visor de imágenes, usa la rueda o + y − para ampliar, arrastra para mover la foto y pulsa 0 para volver al encuadre inicial. El visor usa escalado bilineal en una sola pasada con Direct3D 11. Se conserva la resolución del archivo original. Las imágenes reducidas pueden mostrar bordes más marcados en patrones finos.

- Con una foto abierta, pulsa ← o → para cambiar de imagen. Mantén la tecla presionada para recorrer la carpeta de forma continua. Al soltarla se detiene el avance y se completa la carga de la foto elegida a máxima resolución. Las flechas laterales cambian una foto por clic. La navegación sigue el orden natural de los nombres y al llegar al final vuelve al principio.
- La densidad de la biblioteca cambia directamente, sin animación. La rueda responde desde el primer movimiento y solo suaviza el último tramo.
- Elige el tamaño de las miniaturas con los botones − y + de la biblioteca, Ctrl + rueda o Ctrl + − y Ctrl + +. Pulsa el porcentaje o Ctrl + 0 para volver al tamaño inicial. El número de columnas se adapta al ancho de la ventana.
- La rueda se desplaza con desaceleración. Las miniaturas se amplían al pasar el puntero. Las animaciones respetan las preferencias de accesibilidad de Windows.
- En Configuración, Idioma permite seguir el idioma de Windows o elegir español, inglés, portugués o francés. Si Windows usa otro idioma, se usa inglés. Los cuadros de diálogo del sistema mantienen su idioma de Windows.
- Propiedades abre un panel propio con General y Detalles. Alt + Intro lo abre desde la selección o el visor. El botón Más opciones de Windows da acceso a permisos y atributos avanzados. Los metadatos dependen del archivo y del decodificador. Los campos sin datos se omiten.


- Usa la flecha inferior de la barra lateral o Ctrl + B para contraerla y expandirla. Haz clic en Buscar o en la lupa para escribir. Al pulsar fuera del cuadro, el filtro se conserva y el teclado deja de modificarlo. Esc borra el filtro.
- Al cambiar de sección, el contenido sube suavemente. Se respeta la preferencia de animaciones de Windows. En Configuración puedes cambiar las carpetas de vídeos, música e imágenes.

- Desde Inicio, abre RustyMedia para ver la biblioteca. Haz doble clic sobre una miniatura o pulsa Intro para abrir la selección.
- Haz clic derecho sobre una tarjeta de la biblioteca o dentro del visor para abrir la ubicación, copiar el nombre o la ruta y consultar las propiedades. En reproducción también puedes usar el botón de tres puntos, fijar la ventana y alternar la repetición. El gestor de archivos de Windows solo se solicita al abrir la ubicación.
- La interfaz se ajusta a la escala del monitor. Los controles del vídeo y de la imagen aparecen al mover el puntero. Arrastra la franja superior para mover la ventana.
- Usa Ctrl + O para elegir un archivo. También puedes arrastrar varios archivos a la ventana.
- En vídeo y audio, pulsa Espacio para pausar o continuar, izquierda o derecha para saltar cinco segundos, arriba o abajo para cambiar el volumen y M para silenciar.
- En imágenes, usa la rueda para ampliar, arrastra para desplazar, pulsa R para girar y 0 para ajustar.
- F o F11 activa la pantalla completa. Esc sale de pantalla completa o cierra el visor.
- El volumen inicial es del 52 %. Los ajustes de volumen posteriores se guardan para las siguientes aperturas.

El historial y el volumen se guardan en la carpeta local de RustyMedia del usuario. La sección Recientes conserva un historial propio. El registro de extensiones permite elegir el programa en Windows. Los formatos disponibles dependen del códec y del archivo. Si la imagen no se puede decodificar, el visor intenta mostrar una miniatura de Windows.

## Compilación e instalación

En Windows x64 se necesitan Rust y Cargo con el destino x86_64-pc-windows-gnu, MinGW con windres, curl y tar con compatibilidad con 7z. Los siguientes comandos se ejecutan en PowerShell desde la carpeta del proyecto.

~~~powershell
cargo build --release --locked
.\prepare-engine.ps1
cargo test --release --locked
.\register.ps1
~~~

Cierra las ventanas de RustyMedia antes de actualizar la instalación. El script de preparación descarga una versión concreta de la biblioteca y comprueba su huella SHA-256 y la del archivo comprimido. El script de registro instala el programa para el usuario actual y crea el acceso de Inicio. Las preferencias predeterminadas de Windows se mantienen.

Las pruebas con 28 muestras se ejecutan si existe la carpeta de pruebas externa ../formats y está disponible libmpv. Las muestras multimedia y las dependencias binarias no se incluyen en este paquete de código fuente.

## Créditos

El icono de RustyMedia está en `rustymedia.ico` y contiene once tamaños para Windows. El motor de reproducción procede de [mpv](https://github.com/mpv-player/mpv) mediante la [compilación para Windows de shinchiro](https://github.com/shinchiro/mpv-winbuild-cmake/releases/tag/20261210). El archivo prepare-engine.ps1 especifica la versión utilizada.
