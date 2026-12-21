use super::Workload;
use search_engine::{Document, FieldType, Predicate::*, Schema, SearchRequest, Value::*};

fn schema() -> Schema {
    Schema::new()
        .field("path", FieldType::Keyword)
        .field("kind", FieldType::Keyword)
        .field("bytes", FieldType::Integer)
        .field("text", FieldType::Text)
}

fn projected(id: &str, path: &str, kind: &str, bytes: i64, excerpt: &str) -> Document {
    Document::new(id, 1)
        .field("path", Keyword(path.into()))
        .field("kind", Keyword(kind.into()))
        .field("bytes", Integer(bytes))
        .field("text", Text(excerpt.into()))
}

// document-search db9f9d9, src/test/filesystemCorpus.test.ts, writeFixture.
// Relative paths distinguish the duplicate pair. Only excerpts enter the index.
pub fn documents() -> Workload {
    let notes = "a/notes.md";
    let copy = "b/copy-of-notes.md";
    let page = "a/deep/nested/page.html";
    let plain = "b/plain.txt";
    let markdown = |path| {
        projected(
            path,
            path,
            "md",
            74,
            "Lexical retrieval keeps zeppelin ranking",
        )
    };
    Workload {
        name: "document-search",
        schema: schema(),
        records: vec![
            markdown(notes),
            markdown(copy),
            projected(page, page, "html", 132, "lighthouse keeper counts herring"),
            projected(plain, plain, "txt", 73, "Pantry inventory lists barley"),
        ],
        facet: "kind",
        request: SearchRequest::new(And(vec![
            Range {
                field: "bytes".into(),
                minimum: Some(Integer(74)),
                maximum: None,
            },
            Or(vec![
                TextContains("text".into(), "ZEPPELIN".into()),
                Equals("path".into(), Keyword(page.into())),
            ]),
        ]))
        .sort_by("bytes", false),
        initial: &[
            "a/notes.md",
            "b/copy-of-notes.md",
            "a/deep/nested/page.html",
        ],
        remaining: &["a/deep/nested/page.html"],
    }
}

// media-similarity 3352959, backend/tests/recognition_e2e.rs, metadata filters.
// The two clones inherit dimensions, OCR and EXIF from matching-filtered.
pub fn media() -> Workload {
    let image = |id: &str, source: &str| {
        projected(
            id,
            &format!("{id}.png"),
            "static_image",
            2_000_000,
            "Invoice total due",
        )
        .field("source", Keyword(source.into()))
        .field("width", Integer(80))
        .field("height", Integer(40))
        .field("capture", TimestampMillis(1_710_239_400_000))
    };
    Workload {
        name: "media-similarity",
        schema: schema()
            .field("source", FieldType::Keyword)
            .field("width", FieldType::Integer)
            .field("height", FieldType::Integer)
            .field("capture", FieldType::TimestampMillis),
        records: vec![
            image("matching-filtered", "s3"),
            image("wrong-source", "local"),
            image("wrong-person", "s3"),
        ],
        facet: "source",
        request: SearchRequest::new(And(vec![
            Equals("kind".into(), Keyword("static_image".into())),
            Equals("width".into(), Integer(80)),
            Equals("height".into(), Integer(40)),
            Range {
                field: "capture".into(),
                minimum: Some(TimestampMillis(1_710_239_400_000)),
                maximum: None,
            },
            TextContains("text".into(), "invoice".into()),
        ]))
        .sort_by("capture", true),
        initial: &["matching-filtered", "wrong-person", "wrong-source"],
        remaining: &["wrong-person"],
    }
}
