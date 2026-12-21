mod fixtures;

use search_engine::indexed::{IndexedError, Mutation, TantivyIndex};
use search_engine::{
    Document, Predicate, ReferenceIndex, Schema, SearchError, SearchRequest, Value,
};
use serde_json::json;
use std::{collections::BTreeMap, error::Error, fs, time::Instant};

struct Workload {
    name: &'static str,
    schema: Schema,
    records: Vec<Document>,
    facet: &'static str,
    request: SearchRequest,
    initial: &'static [&'static str],
    remaining: &'static [&'static str],
}

type Result<T> = std::result::Result<T, Box<dyn Error>>;

fn batch(records: &[Document]) -> Vec<Mutation> {
    records
        .iter()
        .cloned()
        .map(|document| Mutation::Upsert { document })
        .collect()
}

fn measure<T, E>(
    operation: impl FnOnce() -> std::result::Result<T, E>,
) -> std::result::Result<(T, u128), E> {
    let start = Instant::now();
    let result = operation()?;
    Ok((result, start.elapsed().as_nanos()))
}

impl Workload {
    fn verify(
        &self,
        index: &TantivyIndex,
        reference: &ReferenceIndex,
        expected: &[&str],
    ) -> Result<()> {
        assert_eq!(index.len(), self.records.len());
        for record in &self.records {
            assert_eq!(index.document(&record.id), Some(record));
        }
        let answer = reference.search(&self.request)?;
        assert_eq!(
            answer
                .hits
                .iter()
                .map(|h| h.id.as_str())
                .collect::<Vec<_>>(),
            expected
        );
        let actual = index.search_with_facets(&self.request, &[self.facet])?;
        assert_eq!(actual.results, answer);
        let mut counts = BTreeMap::new();
        for row in &self.records {
            if expected.contains(&row.id.as_str()) {
                let Value::Keyword(key) = &row.fields[self.facet] else {
                    panic!("expected keyword facet")
                };
                *counts.entry(key.clone()).or_default() += 1usize;
            }
        }
        assert_eq!(actual.facets[self.facet], counts);
        Ok(())
    }

    fn execute(mut self) -> Result<()> {
        let temp = tempfile::tempdir()?;
        let open = || TantivyIndex::open(temp.path(), self.schema.clone());
        let (mut index, startup_ns) = measure(open)?;
        let records = self.records.len();
        let initial = batch(&self.records);
        let (inserted, index_ns) = measure(|| index.apply_batch(&initial))?;
        assert_eq!(inserted, records);
        let mut reference = ReferenceIndex::new(self.schema.clone());
        for row in &self.records {
            reference.upsert(row.clone())?;
        }
        self.verify(&index, &reference, self.initial)?;

        const SAMPLES: usize = 100;
        let mut indexed = Vec::with_capacity(SAMPLES);
        let mut scanned = Vec::with_capacity(SAMPLES);
        let mut max_candidates = 0;
        for _ in 0..SAMPLES {
            let (answer, ns) = measure(|| reference.search(&self.request))?;
            scanned.push(ns);
            let (actual, ns) = measure(|| index.search_with_facets(&self.request, &[]))?;
            indexed.push(ns);
            assert_eq!(answer, actual.results);
            max_candidates = max_candidates.max(actual.work.candidate_documents);
        }
        scanned.sort_unstable();
        indexed.sort_unstable();
        let broad = index.search_with_facets(&SearchRequest::new(Predicate::All), &[])?;
        assert_eq!(
            broad.results,
            reference.search(&SearchRequest::new(Predicate::All))?
        );

        let p95 = (SAMPLES * 95).div_ceil(100) - 1;

        // Withdraw the text projection, then delete a different source.
        let stale = self.records.remove(1);
        let updated = &mut self.records[0];
        updated.revision += 1;
        updated.fields.remove("text");
        let replacement = updated.clone();
        let (_, update_ns) = measure(|| index.upsert(replacement.clone()))?;
        reference.upsert(replacement)?;
        let (_, delete_ns) = measure(|| index.delete(&stale.id, 2))?;
        reference.delete(&stale.id, 2)?;
        self.verify(&index, &reference, self.remaining)?;
        drop(index);
        let (mut index, reopen_ns) = measure(open)?;
        let snapshot = batch(&self.records);
        let mut rebuild_ns = 0;
        for rebuild in [false, true] {
            if rebuild {
                rebuild_ns = measure(|| index.rebuild(&snapshot))?.1;
            }
            assert!(matches!(
                index.upsert(stale.clone()),
                Err(IndexedError::Contract(SearchError::StaleRevision(_)))
            ));
            assert!(matches!(
                reference.upsert(stale.clone()),
                Err(SearchError::StaleRevision(_))
            ));
            assert_eq!(index.latest_revision(&stale.id), Some(2));
            let missing =
                SearchRequest::new(Predicate::Not(Box::new(Predicate::Exists("text".into()))));
            let absent = index.search(&missing)?;
            assert_eq!(absent, reference.search(&missing)?);
            assert_eq!(absent.hits.len(), 1);
            assert_eq!(absent.hits[0].id, self.records[0].id);
            self.verify(&index, &reference, self.remaining)?;
        }
        drop(index);
        let mut bytes = 0;
        for file in fs::read_dir(temp.path())? {
            let meta = file?.metadata()?;
            if meta.is_file() {
                bytes += meta.len();
            }
        }
        println!(
            "{}",
            json!({
                "version":1,"workload":self.name,"records":records,"samples":indexed.len(),
                "startup_ns":startup_ns,"index_ns":index_ns,"update_ns":update_ns,"delete_ns":delete_ns,
                "reopen_ns":reopen_ns,"rebuild_ns":rebuild_ns,"index_bytes":bytes,
                "indexed_p95_ns":indexed[p95],"indexed_max_ns":indexed[SAMPLES - 1],
                "reference_p95_ns":scanned[p95],"reference_max_ns":scanned[SAMPLES - 1],
                "max_candidates":max_candidates,"all_candidates":broad.work.candidate_documents,
                "initial_hits":self.initial,"remaining_hits":self.remaining
            })
        );
        Ok(())
    }
}

pub fn run(name: &str) -> Result<()> {
    for case in [fixtures::documents(), fixtures::media()] {
        if case.name == name {
            return case.execute();
        }
    }
    Err(format!("unknown benchmark workload: {name}").into())
}
