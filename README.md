# RustyMedia

> Tu biblioteca multimedia, rápida, privada y bajo tu control.

<p align="center">
  <a href="https://github.com/SoyRogers/RustyMedia/actions/workflows/build.yml"><img src="https://img.shields.io/github/actions/workflow/status/SoyRogers/RustyMedia/build.yml?label=Build%20%26%20Release&logo=github" alt="Build and Release"></a>
  <a href="https://github.com/SoyRogers/RustyMedia/releases/latest"><img src="https://img.shields.io/github/v/release/SoyRogers/RustyMedia?label=Release&logo=github" alt="Latest release"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-MIT-2ea44f" alt="MIT License"></a>
  <img src="https://img.shields.io/badge/Platform-Windows%2010%2F11-0078D4?logo=windows" alt="Windows 10/11">
  <img src="https://img.shields.io/badge/Rust-2021-orange?logo=rust" alt="Rust 2021">
</p>

<p align="center"><strong>Español</strong> · <strong>English</strong> · <strong>Windows 10/11 x64</strong></p>

RustyMedia es un reproductor multimedia moderno para Windows, creado por **Roger (SoyRogers)** e inspirado en DirectLook de RustyFiles. Reúne fotos, vídeos y música en una experiencia ligera, elegante y rápida, con una biblioteca propia y aceleración gráfica. Está pensado para abrir y cambiar archivos más rápido y consumir menos recursos que el Reproductor multimedia de Windows.

**English:** RustyMedia is a fast, private and polished media player for Windows, created by **Roger (SoyRogers)** and inspired by RustyFiles' DirectLook. It brings photos, videos and music together in one lightweight library with GPU acceleration and a native Windows feel, designed to launch faster and use fewer resources than Windows Media Player.

RustyMedia abre imágenes, vídeos y música en ventanas propias, con biblioteca integrada, navegación fluida y aceleración gráfica. Está diseñado para sentirse como una aplicación nativa de Windows.

<p align="center"><img src="rustymedia.ico" alt="Logo de RustyMedia" width="160"></p>

## Creador y herramientas

RustyMedia fue creado y dirigido íntegramente por Roger (SoyRogers), con asistencia de **OpenAI Codex** y **OpenCode** para iteración, pruebas y revisión del código. La autoría del proyecto pertenece a Roger.

RustyMedia was created and led entirely by Roger (SoyRogers), with assistance from **OpenAI Codex** and **OpenCode** for iteration, testing and code review. Roger is the project author.

## Estado del proyecto

Versión preparada para pruebas públicas. El proyecto compila en Windows x64 y la compilación de GitHub Actions ejecuta las pruebas antes de crear el paquete portable.

Reproductor **independiente** de vídeo, audio e imágenes para Windows 10/11 (x64), con biblioteca propia. Conserva juntos `RustyMedia.exe` y `libmpv-2.dll`.


**English:** standalone media player for Windows with its own library, image/video/audio viewer, album-art playback, instant previews when holding arrow keys, custom right-click menu, automatic library updates, configurable media folders, and standard Windows file dialogs.

## Características

- Biblioteca con secciones Vídeos, Música e Imágenes (cada una en su carpeta; carpetas cambiables en Configuración), Recientes y búsqueda.
- Se actualiza sola al añadir, borrar o renombrar archivos en esas carpetas.
- Miniaturas instantáneas (paralelas + caché en disco) y densidad de cuadrícula ajustable (−/+ o Ctrl+rueda).
- Visor de imágenes con zoom, rotación y navegación entre fotos de la carpeta (←/→ o flechas laterales); precarga de vistas cercanas a tamaño reducido para mantener pulsada la flecha y cambiar al instante, completando el detalle al soltar.
- Reproductor de audio con portada incrustada encajada en su cuadro, metadatos (título, artista, álbum), repetir identificable y porcentaje de volumen.
- Vídeo con aceleración por GPU (Direct3D 11) sin deformar; doble clic para encuadrar, pantalla completa con F11.
- Animaciones al cambiar de sección (el contenido sube), barra lateral contraíble (`Ctrl+B`), tema claro/oscuro según Windows y tipografía Segoe UI Variable Text.
- Menú de clic derecho propio, con el mismo estilo, esquinas redondeadas y fondo con desenfoque; incluye abrir ubicación, copiar ruta/nombre y propiedades.
- Botón de carpeta en el reproductor: abre el Explorador en la ubicación del archivo, con el archivo seleccionado.

## Capturas

![Biblioteca de RustyMedia](docs/biblioteca.png)

![Reproductor de audio](docs/reproductor.png)

![Visor de imágenes](docs/visor-imagen.png)



## Uso rápido

- Doble clic en una miniatura (o Intro) para abrir; `Ctrl+O` para elegir un archivo; arrastra archivos a la ventana.
- Espacio pausa/reproduce, ←/→ salta 5 s (o cambia de foto/pista), ↑/↓ volumen, `M` silencio, `0` encuadre, `R` girar (imágenes), `Esc` salir/cerrar.
- En Configuración puedes elegir la carpeta de cada sección, el idioma de la interfaz y usar «Establecer como predeterminado» para abrir los ajustes oficiales de aplicaciones predeterminadas de Windows.

## Instalación

1. Abre la sección **Releases** de este repositorio.
2. Descarga `RustyMedia-2.5.0-Setup.exe`.
3. Ejecuta el instalador y sigue las instrucciones.

### Aviso de Windows Defender / Windows Defender notice

Windows puede mostrar SmartScreen porque el ejecutable no está firmado digitalmente. Eso no significa que sea malware: RustyMedia es código abierto, puedes revisar su código y descargarlo desde la release oficial. Comprueba el archivo `.sha256` antes de ejecutarlo.

Windows may show SmartScreen because the executable is not digitally signed. This does not mean it is malware: RustyMedia is open source, its source code is available for review, and the installer should be downloaded from the official release. Verify the included `.sha256` file before running it.


El registro es por usuario (HKCU), sin administrador: crea capacidades de aplicación, asociaciones elegibles en «Abrir con», el verbo «Abrir con RustyMedia» en el menú contextual clásico de los archivos multimedia y el acceso en el menú Inicio.

### Windows 11: predeterminado para tus archivos

Windows no permite que una app se imponga como predeterminada: asígnala tú una vez en **Configuración → Aplicaciones → Aplicaciones predeterminadas → RustyMedia** y marca los tipos que quieras (mp4, mkv, mp3, jpg…). También puedes abrir esa página desde el botón «Aplicaciones predeterminadas de Windows…» en la Configuración de la app. Hecho eso, el doble clic en el Explorador de Windows o en cualquier explorador compatible con las asociaciones estándar (por ejemplo, RustyFiles o Arke Files) abre los archivos aquí.

## Requisitos

- Windows 10 (1809 o posterior) o Windows 11, x64. En ARM64 funciona emulado.
- Controladores gráficos al día (el motor usa Direct3D 11; la versión probada incluye el cargador Vulkan del sistema).
- El ejecutable no está firmado: Windows puede mostrar SmartScreen la primera vez («Más información» → «Ejecutar de todas formas»). Cada ZIP incluye su `SHA256SUMS`-equivalente (`.sha256`) junto al artefacto en la release.

## Compilar desde el código

En Windows x64 se necesitan Rust y Cargo con el destino `x86_64-pc-windows-gnu`, MinGW con `windres`, `curl` y `tar` con compatibilidad 7z:

```powershell
cargo build --release --locked
.\prepare-engine.ps1   # descarga libmpv con verificación SHA-256
cargo test --release --locked
.\register.ps1
```

Consulta [LEEME.md](LEEME.md) para el uso detallado. Sin la carpeta externa de muestras (`../formats`), la prueba de renderizado con muestras se omite y el resto de tests pasa igualmente.

## Privacidad

Sin telemetría ni red: solo lee tus carpetas multimedia y guarda historial, volumen y ajustes en `%LOCALAPPDATA%\RustyMedia`.

## Licencias y créditos

- Código de esta app: [MIT](LICENSE).
- El icono de RustyMedia se encuentra en [rustymedia.ico](rustymedia.ico). 
- Motor de reproducción: [mpv](https://github.com/mpv-player/mpv) (GPLv2+/LGPLv2.1+, ver la carpeta `licenses/`), compilación de Windows de [shinchiro](https://github.com/shinchiro/mpv-winbuild-cmake/releases/tag/20261210); `prepare-engine.ps1` descarga una versión concreta y verifica su huella SHA-256.
