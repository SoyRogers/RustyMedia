use std::cell::Cell;
#[link(name = "kernel32")]
extern "system" {
    fn GetUserDefaultUILanguage() -> u16;
}
pub const LANGS: [&str; 5] = [
    "Idioma de Windows",
    "Español",
    "English",
    "Português",
    "Français",
];
fn path() -> std::path::PathBuf {
    std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default())
        .join(r"RustyMedia\language.txt")
}
fn read() -> usize {
    std::fs::read_to_string(path())
        .ok()
        .and_then(|s| s.trim().parse().ok())
        .filter(|n: &usize| *n < LANGS.len())
        .unwrap_or(0)
}
thread_local! {static CHOICE:Cell<usize>=Cell::new(read());}
pub fn selected() -> usize {
    CHOICE.get()
}
pub fn choose(i: usize) {
    if i >= LANGS.len() {
        return;
    }
    let file = path();
    let _ = std::fs::create_dir_all(file.parent().unwrap());
    let _ = std::fs::write(file, i.to_string());
    CHOICE.set(i);
}
pub fn reload() -> bool {
    let last = selected();
    CHOICE.set(read());
    last != selected()
}
fn system(code: u16) -> usize {
    match code & 0x3ff {
        10 => 0,
        22 => 2,
        12 => 3,
        _ => 1,
    }
}
pub fn tr(text: &str) -> &str {
    let lang = match selected() {
        0 => system(unsafe { GetUserDefaultUILanguage() }),
        n => n - 1,
    };
    if lang == 0 {
        return text;
    }
    match text {
        "Idioma" => ["Language", "Idioma", "Langue"][lang - 1],
        "Idioma de Windows" => {
            ["Windows language", "Idioma do Windows", "Langue de Windows"][lang - 1]
        }
        "Página principal" => ["Home", "Início", "Accueil"][lang - 1],
        "Vídeos" => ["Videos", "Vídeos", "Vidéos"][lang - 1],
        "Música" => ["Music", "Música", "Musique"][lang - 1],
        "Imágenes" => ["Pictures", "Imagens", "Images"][lang - 1],
        "Recientes" => ["Recent", "Recentes", "Récents"][lang - 1],
        "Configuración" => ["Settings", "Configurações", "Paramètres"][lang - 1],
        "Buscar" => ["Search", "Pesquisar", "Rechercher"][lang - 1],
        "Contraer" => ["Collapse", "Recolher", "Réduire"][lang - 1],
        "Resultados" => ["Results", "Resultados", "Résultats"][lang - 1],
        "Abrir archivo" => ["Open file", "Abrir arquivo", "Ouvrir"][lang - 1],
        "Cargando biblioteca…" => ["Loading library…", "Carregando…", "Chargement…"][lang - 1],
        "Coincidencias" => ["Matches", "Correspondências", "Correspondances"][lang - 1],
        "Abiertos con RustyMedia" => [
            "Recently opened",
            "Abertos recentemente",
            "Ouverts récemment",
        ][lang - 1],
        "Recientes y biblioteca" => [
            "Recent and library",
            "Recentes e biblioteca",
            "Récents et bibliothèque",
        ][lang - 1],
        "Biblioteca multimedia" => {
            ["Media library", "Biblioteca multimídia", "Médiathèque"][lang - 1]
        }
        "archivo" => ["file", "arquivo", "fichier"][lang - 1],
        "archivos" => ["files", "arquivos", "fichiers"][lang - 1],
        "Preparando la biblioteca" => [
            "Preparing your library",
            "Preparando a biblioteca",
            "Préparation de la médiathèque",
        ][lang - 1],
        "Sin coincidencias" => ["No matches", "Sem resultados", "Aucun résultat"][lang - 1],
        "Abre tu primer archivo" => [
            "Open your first file",
            "Abra seu primeiro arquivo",
            "Ouvrez votre premier fichier",
        ][lang - 1],
        "Arrastra archivos aquí o usa Ctrl + O" => [
            "Drop files here or press Ctrl + O",
            "Arraste arquivos aqui ou use Ctrl + O",
            "Déposez des fichiers ici ou appuyez sur Ctrl + O",
        ][lang - 1],
        "Carpetas de cada sección" => [
            "Library folders",
            "Pastas da biblioteca",
            "Dossiers de la médiathèque",
        ][lang - 1],
        "Elige dónde busca RustyMedia los vídeos, la música y las imágenes." => [
            "Choose where to look for videos, music and pictures.",
            "Escolha onde buscar vídeos, músicas e imagens.",
            "Choisissez les dossiers de vos vidéos, musiques et images.",
        ][lang - 1],
        "(sin carpeta disponible)" => [
            "(no folder available)",
            "(sem pasta disponível)",
            "(aucun dossier)",
        ][lang - 1],
        "Cambiar…" => ["Change…", "Alterar…", "Modifier…"][lang - 1],
        "Restablecer" => ["Reset", "Restaurar", "Réinitialiser"][lang - 1],
        "Carpeta predeterminada de la sección" => [
            "Default folder for this section",
            "Pasta padrão da seção",
            "Dossier par défaut",
        ][lang - 1],
        "Seleccionar carpeta" => {
            ["Select folder", "Selecionar pasta", "Choisir un dossier"][lang - 1]
        }
        "Imágenes, vídeos y música" => [
            "Pictures, videos and music",
            "Imagens, vídeos e músicas",
            "Images, vidéos et musique",
        ][lang - 1],
        "Todos los archivos" => ["All files", "Todos os arquivos", "Tous les fichiers"][lang - 1],
        "RustyMedia · Abrir" => [
            "RustyMedia · Open",
            "RustyMedia · Abrir",
            "RustyMedia · Ouvrir",
        ][lang - 1],
        "Abrir en ventana nueva" => [
            "Open in new window",
            "Abrir em nova janela",
            "Ouvrir dans une fenêtre",
        ][lang - 1],
        "Abrir ubicación del archivo" => [
            "Show in folder",
            "Abrir local do arquivo",
            "Afficher dans le dossier",
        ][lang - 1],
        "Copiar ruta" => ["Copy path", "Copiar caminho", "Copier le chemin"][lang - 1],
        "Copiar nombre" => ["Copy name", "Copiar nome", "Copier le nom"][lang - 1],
        "Propiedades" => ["Properties", "Propriedades", "Propriétés"][lang - 1],
        "Alt+Intro" => ["Alt+Enter", "Alt+Enter", "Alt+Entrée"][lang - 1],
        "Intro" => ["Enter", "Enter", "Entrée"][lang - 1],
        "Espacio" => ["Space", "Espaço", "Espace"][lang - 1],
        "Pista anterior" => ["Previous track","Faixa anterior","Piste précédente"][lang-1],
        "Pista siguiente" => ["Next track","Próxima faixa","Piste suivante"][lang-1],
        "Imagen anterior" => ["Previous image", "Imagem anterior", "Image précédente"][lang - 1],
        "Imagen siguiente" => ["Next image", "Próxima imagem", "Image suivante"][lang - 1],
        "Ajustar imagen" => ["Fit image", "Ajustar imagem", "Ajuster l’image"][lang - 1],
        "Acercar" => ["Zoom in", "Ampliar", "Zoom avant"][lang - 1],
        "Alejar" => ["Zoom out", "Reduzir", "Zoom arrière"][lang - 1],
        "Girar 90°" => ["Rotate 90°", "Girar 90°", "Pivoter de 90°"][lang - 1],
        "Volver a reproducir" => ["Replay", "Reproduzir novamente", "Relire"][lang - 1],
        "Reproducir" => ["Play", "Reproduzir", "Lire"][lang - 1],
        "Pausar" => ["Pause", "Pausar", "Pause"][lang - 1],
        "Activar sonido" => ["Unmute", "Ativar som", "Activer le son"][lang - 1],
        "Silenciar" => ["Mute", "Silenciar", "Couper le son"][lang - 1],
        "Desactivar repetición" => [
            "Stop repeating",
            "Desativar repetição",
            "Désactiver la répétition",
        ][lang - 1],
        "Repetir archivo" => ["Repeat file", "Repetir arquivo", "Répéter le fichier"][lang - 1],
        "Salir de pantalla completa" => [
            "Exit full screen",
            "Sair da tela cheia",
            "Quitter le plein écran",
        ][lang - 1],
        "Pantalla completa" => ["Full screen", "Tela cheia", "Plein écran"][lang - 1],
        "Dejar de fijar ventana" => {
            ["Unpin window", "Desafixar janela", "Détacher la fenêtre"][lang - 1]
        }
        "Siempre visible" => [
            "Always on top",
            "Sempre visível",
            "Toujours au premier plan",
        ][lang - 1],
        "Abrir otro archivo…" => [
            "Open another file…",
            "Abrir outro arquivo…",
            "Ouvrir un autre fichier…",
        ][lang - 1],
        "Vista previa de Windows" => [
            "Windows preview",
            "Visualização do Windows",
            "Aperçu Windows",
        ][lang - 1],
        "Abriendo…" => ["Opening…", "Abrindo…", "Ouverture…"][lang - 1],
        "Ajustar" => ["Fit", "Ajustar", "Ajuster"][lang - 1],
        "General" => ["General", "Geral", "Général"][lang - 1],
        "Detalles" => ["Details", "Detalhes", "Détails"][lang - 1],
        "Tipo" => ["Type", "Tipo", "Type"][lang - 1],
        "Tamaño" => ["Size", "Tamanho", "Taille"][lang - 1],
        "Ubicación" => ["Location", "Local", "Emplacement"][lang - 1],
        "Creado" => ["Created", "Criação", "Création"][lang - 1],
        "Modificado" => ["Modified", "Modificação", "Modification"][lang - 1],
        "Último acceso" => ["Last accessed", "Último acesso", "Dernier accès"][lang - 1],
        "Atributos" => ["Attributes", "Atributos", "Attributs"][lang - 1],
        "Solo lectura" => ["Read-only", "Somente leitura", "Lecture seule"][lang - 1],
        "Oculto" => ["Hidden", "Oculto", "Masqué"][lang - 1],
        "Normal" => ["Normal", "Normal", "Normal"][lang - 1],
        "Cerrar" => ["Close", "Fechar", "Fermer"][lang - 1],
        "Más opciones de Windows" => [
            "More Windows options",
            "Mais opções do Windows",
            "Options Windows",
        ][lang - 1],
        "Título" => ["Title", "Título", "Titre"][lang - 1],
        "Artista" => ["Artist", "Artista", "Artiste"][lang - 1],
        "Álbum" => ["Album", "Álbum", "Album"][lang - 1],
        "Año" => ["Year", "Ano", "Année"][lang - 1],
        "Género" => ["Genre", "Gênero", "Genre"][lang - 1],
        "Pista" => ["Track", "Faixa", "Piste"][lang - 1],
        "Duración" => ["Duration", "Duração", "Durée"][lang - 1],
        "Resolución" => ["Resolution", "Resolução", "Résolution"][lang - 1],
        "Fotogramas" => ["Frame rate", "Quadros", "Fréquence"][lang - 1],
        "Formato" => ["Format", "Formato", "Format"][lang - 1],
        "Sin metadatos adicionales" => [
            "No additional metadata",
            "Sem outros metadados",
            "Aucune autre métadonnée",
        ][lang - 1],
        "Leyendo detalles…" => [
            "Reading details…",
            "Lendo detalhes…",
            "Lecture des détails…",
        ][lang - 1],
        "El archivo no está disponible." => [
            "File unavailable.",
            "Arquivo indisponível.",
            "Fichier indisponible.",
        ][lang - 1],
        "No se pudo decodificar este archivo." => [
            "Unable to decode this file.",
            "Não foi possível decodificar este arquivo.",
            "Décodage impossible.",
        ][lang - 1],
        "La ruta no es válida." => {
            ["Invalid path.", "Caminho inválido.", "Chemin non valide."][lang - 1]
        }
        "No se encuentra el archivo o no está disponible." => [
            "File missing or unavailable.",
            "Arquivo ausente ou indisponível.",
            "Fichier absent ou indisponible.",
        ][lang - 1],
        "Windows no pudo completar la acción sobre este archivo." => [
            "Windows could not complete this action.",
            "O Windows não conseguiu concluir esta ação.",
            "Windows n’a pas pu effectuer cette action.",
        ][lang - 1],
        _ => text,
    }
}
#[test]
fn translations() {
    assert_eq!(system(0x0c0a), 0);
    assert_eq!(system(0x0409), 1);
    for (i, word) in [
        (1, "Propiedades"),
        (2, "Properties"),
        (3, "Propriedades"),
        (4, "Propriétés"),
    ] {
        CHOICE.set(i);
        assert_eq!(tr("Propiedades"), word);
    }
}
