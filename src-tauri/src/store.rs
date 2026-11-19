use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    io::{self, BufReader, BufWriter, Write},
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};
use tempfile::NamedTempFile;
use uuid::Uuid;

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Category {
    Work,
    Personal,
    #[default]
    Other,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Commitment {
    pub id: String,
    pub text: String,
    pub due_at: u64,
    #[serde(default)]
    pub category: Category,
}

pub struct Store {
    path: PathBuf,
    items: Vec<Commitment>,
    completed: Option<(Commitment, u64)>,
}

impl Store {
    pub fn open(path: PathBuf) -> io::Result<Self> {
        let mut items: Vec<Commitment> = match File::open(&path) {
            Ok(file) => serde_json::from_reader(BufReader::new(file))?,
            Err(error) if error.kind() == io::ErrorKind::NotFound => Vec::new(),
            Err(error) => return Err(error),
        };
        items.sort_by_key(|item| item.due_at);
        Ok(Self { path, items, completed: None })
    }

    pub fn items(&self) -> &[Commitment] {
        &self.items
    }

    pub fn add(&mut self, text: String, due_at: u64, category: Category) -> Result<(), String> {
        let text = validated_text(&text)?;
        validate_future(due_at)?;
        let mut items = self.items.clone();
        items.push(Commitment {
            id: Uuid::new_v4().to_string(),
            text: text.into(),
            due_at,
            category,
        });
        self.save(items)
    }

    pub fn edit(&mut self, id: &str, text: String, due_at: u64, category: Option<Category>) -> Result<(), String> {
        let text = validated_text(&text)?;
        let mut items = self.items.clone();
        let item = items.iter_mut().find(|item| item.id == id)
            .ok_or("This commitment is no longer pending.")?;
        if due_at != item.due_at {
            validate_future(due_at)?;
        }
        item.text = text.into();
        item.due_at = due_at;
        if let Some(category) = category {
            item.category = category;
        }
        self.save(items)
    }

    pub fn resolve(&mut self, id: &str, snooze: bool) -> Result<Option<u64>, String> {
        let mut items = self.items.clone();
        let index = items.iter().position(|item| item.id == id)
            .ok_or("This commitment is no longer pending.")?;
        if snooze {
            items[index].due_at = now_ms() + 15 * 60 * 1_000;
            self.save(items)?;
            return Ok(None);
        }
        let item = items.remove(index);
        self.save(items)?;
        let expires = now_ms() + 10_000;
        self.completed = Some((item, expires));
        Ok(Some(expires))
    }

    pub fn undo(&mut self, id: &str) -> Result<(), String> {
        let (item, _) = self.completed.as_ref()
            .filter(|(item, expires)| item.id == id && now_ms() < *expires)
            .ok_or("The Undo window has closed.")?;
        let mut items = self.items.clone();
        items.push(item.clone());
        self.save(items)?;
        self.completed = None;
        Ok(())
    }

    fn save(&mut self, mut items: Vec<Commitment>) -> Result<(), String> {
        items.sort_by_key(|item| item.due_at);
        self.write(&items).map_err(|error| format!("Could not save the inbox: {error}"))?;
        self.items = items;
        Ok(())
    }

    fn write(&self, items: &[Commitment]) -> io::Result<()> {
        let directory = self.path.parent().ok_or(io::ErrorKind::InvalidInput)?;
        fs::create_dir_all(directory)?;
        let mut file = NamedTempFile::new_in(directory)?;
        {
            let mut writer = BufWriter::new(file.as_file_mut());
            serde_json::to_writer(&mut writer, items)?;
            writer.flush()?;
        }
        file.as_file().sync_all()?;
        file.persist(&self.path).map_err(|error| error.error)?;
        Ok(())
    }
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64
}

fn validated_text(text: &str) -> Result<&str, String> {
    let text = text.trim();
    if text.is_empty() || text.chars().count() > 1_000 {
        return Err("Enter a commitment between 1 and 1,000 characters.".into());
    }
    Ok(text)
}

fn validate_future(due_at: u64) -> Result<(), String> {
    if due_at <= now_ms() || due_at > 8_640_000_000_000_000 {
        return Err("Choose a valid time in the future.".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restores_snoozes_and_completes_an_item() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("commitments.json");
        let mut store = Store::open(path.clone()).unwrap();
        let due_at = now_ms() + 60_000;
        store.add("  Send the revised deck  ".into(), due_at, Category::Work).unwrap();
        let mut reopened = Store::open(path.clone()).unwrap();
        let id = reopened.items()[0].id.clone();
        assert_eq!(reopened.items()[0].text, "Send the revised deck");
        assert_eq!(reopened.items()[0].category, Category::Work);
        reopened.resolve(&id, true).unwrap();
        assert!(reopened.items()[0].due_at > due_at);
        let rescheduled = due_at + 60_000;
        reopened.edit(&id, "Send both decks".into(), rescheduled, Some(Category::Personal)).unwrap();
        assert!(reopened.resolve(&id, false).unwrap().is_some());
        assert!(Store::open(path.clone()).unwrap().items().is_empty());
        reopened.undo(&id).unwrap();
        assert!(reopened.undo(&id).is_err());
        let saved = Store::open(path).unwrap();
        assert_eq!(saved.items()[0].id, id);
        assert_eq!(saved.items()[0].text, "Send both decks");
        assert_eq!(saved.items()[0].due_at, rescheduled);
        assert_eq!(saved.items()[0].category, Category::Personal);
    }

    #[test]
    fn opens_commitments_saved_before_categories_were_added() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("commitments.json");
        fs::write(&path, r#"[{"id":"old","text":"Previous reminder","dueAt":1000}]"#).unwrap();
        let store = Store::open(path).unwrap();
        assert_eq!(store.items()[0].category, Category::Other);
    }
}
