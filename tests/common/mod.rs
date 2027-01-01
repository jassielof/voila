use std::sync::OnceLock;

use typst::diag::{FileError, FileResult};
use typst::foundations::{Bytes, Datetime, Duration};
use typst::syntax::{FileId, RootedPath, Source, VirtualPath, VirtualRoot};
use typst::text::{Font, FontBook};
use typst::utils::LazyHash;
use typst::{Library, LibraryExt, World};
use typst_pdf::{PdfOptions, Timestamp};

struct SharedEnv {
    library: LazyHash<Library>,
    book: LazyHash<FontBook>,
    fonts: Vec<Font>,
}

fn shared_env() -> &'static SharedEnv {
    static ENV: OnceLock<SharedEnv> = OnceLock::new();
    ENV.get_or_init(|| {
        let mut book = FontBook::new();
        let mut fonts = Vec::new();
        for data in typst_assets::fonts() {
            let buffer = Bytes::new(data);
            for font in Font::iter(buffer) {
                book.push(font.info().clone());
                fonts.push(font);
            }
        }
        SharedEnv {
            library: LazyHash::new(Library::default()),
            book: LazyHash::new(book),
            fonts,
        }
    })
}

struct IsolatedWorld {
    env: &'static SharedEnv,
    main: FileId,
    source: Source,
}

impl IsolatedWorld {
    fn new(text: &str) -> Self {
        let main = RootedPath::new(
            VirtualRoot::Project,
            VirtualPath::new("main.typ").expect("valid virtual path"),
        )
        .intern();
        Self {
            env: shared_env(),
            main,
            source: Source::new(main, text.to_string()),
        }
    }
}

impl World for IsolatedWorld {
    fn library(&self) -> &LazyHash<Library> {
        &self.env.library
    }

    fn book(&self) -> &LazyHash<FontBook> {
        &self.env.book
    }

    fn main(&self) -> FileId {
        self.main
    }

    fn source(&self, id: FileId) -> FileResult<Source> {
        if id == self.main {
            Ok(self.source.clone())
        } else {
            Err(FileError::NotFound(id.vpath().get_without_slash().into()))
        }
    }

    fn file(&self, id: FileId) -> FileResult<Bytes> {
        Err(FileError::NotFound(id.vpath().get_without_slash().into()))
    }

    fn font(&self, index: usize) -> Option<Font> {
        self.env.fonts.get(index).cloned()
    }

    fn today(&self, _offset: Option<Duration>) -> Option<Datetime> {
        Datetime::from_ymd(1970, 1, 1)
    }
}

/// Compiles standalone Typst source in-process to a deterministic PDF using embedded fonts.
pub fn compile_pdf(typst_source: &str) -> Vec<u8> {
    let world = IsolatedWorld::new(typst_source);
    let warned = typst::compile(&world);
    let document = warned.output.unwrap_or_else(|errors| {
        let details = errors
            .iter()
            .map(|e| e.message.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        panic!("typst compile failed:\n{details}\n--- SOURCE ---\n{typst_source}");
    });

    let options = PdfOptions {
        timestamp: Some(Timestamp::new_utc(
            Datetime::from_ymd_hms(1970, 1, 1, 0, 0, 0).unwrap(),
        )),
        ..Default::default()
    };

    typst_pdf::pdf(&document, &options).unwrap_or_else(|errors| {
        let details = errors
            .iter()
            .map(|e| e.message.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        panic!("typst pdf export failed:\n{details}\n--- SOURCE ---\n{typst_source}");
    })
}
