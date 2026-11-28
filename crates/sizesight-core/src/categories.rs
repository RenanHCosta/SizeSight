//! File-type categories derived from extensions.

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Category {
    Folder = 0,
    Video,
    Image,
    Audio,
    Archive,
    Document,
    Code,
    Executable,
    DiskImage,
    System,
    Other,
}

impl Category {
    pub const ALL_FILES: [Category; 10] = [
        Category::Video,
        Category::Image,
        Category::Audio,
        Category::Archive,
        Category::DiskImage,
        Category::Document,
        Category::Code,
        Category::Executable,
        Category::System,
        Category::Other,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Category::Folder => "Pastas",
            Category::Video => "Vídeos",
            Category::Image => "Imagens",
            Category::Audio => "Áudio",
            Category::Archive => "Compactados",
            Category::Document => "Documentos",
            Category::Code => "Código e build",
            Category::Executable => "Programas",
            Category::DiskImage => "Imagens de disco",
            Category::System => "Sistema",
            Category::Other => "Outros",
        }
    }
}

/// Extension (lowercase, without dot) of a file name, if any.
pub fn extension(name: &str) -> Option<&str> {
    let dot = name.rfind('.')?;
    if dot == 0 || dot + 1 == name.len() {
        return None;
    }
    let ext = &name[dot + 1..];
    (ext.len() <= 12).then_some(ext)
}

pub fn category_of(name: &str) -> Category {
    let Some(ext) = extension(name) else {
        return Category::Other;
    };
    let mut buf = [0u8; 12];
    let n = ext.len();
    for (i, b) in ext.bytes().enumerate() {
        buf[i] = b.to_ascii_lowercase();
    }
    let ext = std::str::from_utf8(&buf[..n]).unwrap_or("");
    use Category::*;
    match ext {
        "mp4" | "mkv" | "avi" | "mov" | "wmv" | "webm" | "m4v" | "flv" | "mpg" | "mpeg" | "mts" | "m2ts" | "3gp"
        | "vob" => Video,
        "jpg" | "jpeg" | "png" | "gif" | "bmp" | "webp" | "tif" | "tiff" | "heic" | "heif" | "raw" | "cr2" | "cr3"
        | "nef" | "arw" | "dng" | "psd" | "svg" | "ico" | "avif" | "jxl" | "xcf" | "kra" | "exr" | "hdr" | "tga"
        | "dds" => Image,
        "mp3" | "flac" | "wav" | "aac" | "ogg" | "opus" | "m4a" | "wma" | "aiff" | "alac" | "mid" | "midi" => Audio,
        "zip" | "rar" | "7z" | "tar" | "gz" | "tgz" | "bz2" | "xz" | "zst" | "lz4" | "cab" | "lzma" | "pak"
        | "nupkg" | "whl" | "jar" | "apk" | "crate" => Archive,
        "iso" | "img" | "vhd" | "vhdx" | "vmdk" | "vdi" | "qcow2" | "wim" | "esd" | "dmg" => DiskImage,
        "pdf" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "odt" | "ods" | "odp" | "txt" | "md" | "rtf"
        | "epub" | "csv" | "pst" | "ost" | "one" | "mobi" | "tex" => Document,
        "rs" | "c" | "h" | "cpp" | "hpp" | "cc" | "cs" | "java" | "kt" | "py" | "pyc" | "js" | "mjs" | "ts" | "tsx"
        | "jsx" | "go" | "rb" | "php" | "swift" | "html" | "css" | "scss" | "json" | "xml" | "yaml" | "yml"
        | "toml" | "lock" | "o" | "obj" | "a" | "lib" | "pdb" | "rlib" | "rmeta" | "class" | "map" | "wasm"
        | "ipynb" | "sql" | "sh" | "ps1" | "bat" | "cmd" | "idx" | "pack" | "d" | "ilk" | "pch" | "ipch" | "tlog" => {
            Code
        }
        "exe" | "msi" | "msix" | "appx" | "msixbundle" | "appxbundle" | "dll" | "so" | "dylib" | "msp" | "com"
        | "scr" | "node" => Executable,
        "sys" | "dat" | "log" | "etl" | "evtx" | "tmp" | "bak" | "dmp" | "mdmp" | "hdmp" | "cat" | "mui" | "db"
        | "sqlite" | "edb" | "chk" | "jrs" | "regtrans-ms" | "blf" | "cache" | "manifest" | "ldf" | "mdf" | "ndf" => {
            System
        }
        _ => Other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn categorizes() {
        assert_eq!(category_of("Movie.MKV"), Category::Video);
        assert_eq!(category_of("photo.jpeg"), Category::Image);
        assert_eq!(category_of("setup.exe"), Category::Executable);
        assert_eq!(category_of(".gitignore"), Category::Other);
        assert_eq!(category_of("noext"), Category::Other);
        assert_eq!(category_of("pagefile.sys"), Category::System);
        assert_eq!(extension("archive.tar.gz"), Some("gz"));
    }
}
