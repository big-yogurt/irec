//! Локальный дисковый журнал при недоступности PostgreSQL.
//!
//! Оконечные результаты пишутся в локальный журнал ограниченного объёма
//! и затем повторяются с теми же идентификаторами. При заполнении журнала
//! сервис сообщает об ограничении и перестаёт принимать новые события,
//! уже принятые не теряет.
//!
//! Формат: одна JSON-строка на событие в файле journal.jsonl.
//! Идентификатор события назначается до записи в журнал,
//! поэтому повторная отправка не создаёт дублей: при вставке в БД
//! используется ON CONFLICT DO NOTHING по идентификатору события.

use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use super::model::{DecodeAttempt, ScanEvent};

const JOURNAL_FILE: &str = "journal.jsonl";

/// A stored event and its related writes, replayed in the same transaction.
#[derive(serde::Serialize, serde::Deserialize)]
pub(crate) struct JournalEntry {
    #[serde(flatten)]
    pub event: ScanEvent,
    #[serde(default)]
    pub camera: Option<(String, String)>,
    #[serde(default)]
    pub attempts: Vec<DecodeAttempt>,
    #[serde(default)]
    pub diagnostic: Option<super::DiagnosticRecord>,
}

const MAX_BYTES: u64 = 64 * 1024 * 1024;

/// Дисковый журнал событий.
#[derive(Clone)]
pub struct DiskJournal {
    path: PathBuf,
    max_events: usize,
    cached_count: std::cell::Cell<Option<(u64, usize)>>,
}

impl DiskJournal {
    /// Создать журнал в каталоге data_dir.
    pub fn new(data_dir: impl AsRef<Path>, max_events: usize) -> Self {
        Self {
            path: data_dir.as_ref().join(JOURNAL_FILE),
            max_events,
            cached_count: std::cell::Cell::new(None),
        }
    }

    /// Записать событие в журнал. Возвращает false, если журнал переполнен
    /// (тогда сервис сообщает об ограничении и перестаёт принимать новые события).
    pub(crate) fn append(&self, event: &JournalEntry) -> Result<bool, std::io::Error> {
        let line = serde_json::to_string(event).map_err(std::io::Error::other)?;
        if let Some(directory) = self.path.parent() {
            fs::create_dir_all(directory)?;
        }
        let mut file = OpenOptions::new()
            .create(true)
            .read(true)
            .append(true)
            .open(&self.path)?;
        let end = remove_partial_line(&mut file)?;
        let count = match self.cached_count.get() {
            Some((size, count)) if size == end => count,
            _ => self.count()?,
        };
        let next = end.saturating_add(line.len() as u64 + 1);
        if next > MAX_BYTES || count >= self.max_events {
            return Ok(false);
        }
        writeln!(file, "{line}")?;
        file.sync_data()?;
        if end == 0 {
            self.sync_directory()?;
        }
        self.cached_count.set(Some((next, count + 1)));
        Ok(true)
    }

    /// Прочитать все события журнала (в порядке записи).
    pub(crate) fn read_all(&self) -> Result<Vec<JournalEntry>, std::io::Error> {
        if !self.path.exists() {
            return Ok(Vec::new());
        }

        let file = File::open(&self.path)?;
        let mut reader = BufReader::new(file);
        let mut events = Vec::new();
        let mut line = Vec::new();
        while reader.read_until(b'\n', &mut line)? > 0 {
            // Only a missing final newline can be attributed to an interrupted append.
            if !line.ends_with(b"\n") {
                break;
            }
            if !line.iter().all(u8::is_ascii_whitespace) {
                events.push(
                    serde_json::from_slice::<JournalEntry>(&line).map_err(|error| {
                        std::io::Error::new(std::io::ErrorKind::InvalidData, error)
                    })?,
                );
            }
            line.clear();
        }

        Ok(events)
    }

    /// Удалить события с индексами ids из журнала (после успешной отправки).
    /// Переписывает файл атомарно: во временный файл, затем переименование.
    pub fn remove_sent(
        &self,
        sent_ids: &std::collections::HashSet<i64>,
    ) -> Result<(), std::io::Error> {
        let events = self.read_all()?;
        let remaining: Vec<JournalEntry> = events
            .into_iter()
            .filter(|e| !sent_ids.contains(&e.event.id.unwrap_or(i64::MIN)))
            .collect();

        let tmp = self.path.with_extension("tmp");
        {
            let mut file = File::create(&tmp)?;
            for event in &remaining {
                let line = serde_json::to_string(event)
                    .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
                writeln!(file, "{}", line)?;
                file.flush()?;
            }
            file.sync_all()?;
        }
        fs::rename(&tmp, &self.path)?;
        self.cached_count.set(None);
        self.sync_directory()
    }

    fn sync_directory(&self) -> std::io::Result<()> {
        #[cfg(unix)]
        if let Some(directory) = self.path.parent() {
            File::open(directory)?.sync_all()?;
        }

        Ok(())
    }

    /// Число событий в журнале.
    pub fn count(&self) -> Result<usize, std::io::Error> {
        if !self.path.exists() {
            return Ok(0);
        }

        let file = File::open(&self.path)?;
        let reader = BufReader::new(file);
        let mut count = 0;
        for line in reader.lines() {
            if line?.trim().is_empty() {
                continue;
            }
            count += 1;
        }
        Ok(count)
    }
}

fn remove_partial_line(file: &mut File) -> std::io::Result<u64> {
    let end = file.seek(SeekFrom::End(0))?;
    let mut position = end;
    let mut block = [0; 4096];
    while position > 0 {
        let size = position.min(block.len() as u64) as usize;
        position -= size as u64;
        file.seek(SeekFrom::Start(position))?;
        file.read_exact(&mut block[..size])?;
        if let Some(newline) = block[..size].iter().rposition(|byte| *byte == b'\n') {
            position += newline as u64 + 1;
            break;
        }
    }
    if position < end {
        file.set_len(position)?;
    }
    Ok(position)
}
