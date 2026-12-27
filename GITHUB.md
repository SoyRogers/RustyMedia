# Datos para publicar en GitHub

## Nombre del repositorio

`rustymedia`

## Título sugerido

`RustyMedia · fast, private media player for Windows`

## Descripción corta

`Fast, private and independent image, video and music player for Windows 10/11, created by Roger (SoyRogers) with Codex and OpenCode.`

## Temas sugeridos

`vibecoding`, `rust`, `rustymedia`, `windows`, `media-player`, `video-player`, `audio-player`, `image-viewer`, `mpv`, `direct3d11`, `desktop-app`

## Texto para la página del proyecto

RustyMedia es un reproductor multimedia independiente para Windows 10 y 11. Incluye una biblioteca propia, visor de imágenes con zoom y navegación, reproducción de vídeo con Direct3D 11, metadatos de audio, caché de miniaturas y controles con estilo nativo de Windows. Funciona con el Explorador de Windows y cualquier explorador de archivos que respete las asociaciones estándar, como RustyFiles o Arke Files.

La aplicación mantiene sus archivos multimedia, historial y configuración en el perfil local del usuario. El paquete portable contiene el ejecutable, `libmpv-2.dll`, el instalador por usuario y las licencias correspondientes.

## Capturas incluidas

- docs/reproductor.png muestra el reproductor de audio.

## Publicación recomendada

1. Crear un repositorio público llamado `rustymedia`.
2. Añadir el contenido de esta carpeta.
3. Comprobar que la acción `Build` termina correctamente.
4. Crear una etiqueta de versión, por ejemplo `v2.5.0`.
5. Adjuntar `RustyMedia-win-x64.zip` y su archivo `.sha256` desde la acción de GitHub.
6. Adjuntar también `RustyMedia-2.5.0-Setup.exe` y su archivo `.sha256`.

## Nota legal

El código de RustyMedia está bajo MIT. El motor mpv y sus componentes conservan sus propias licencias, incluidas en `licenses/`. El proyecto no debe presentarse como una aplicación oficial de Microsoft o RustyFiles.
