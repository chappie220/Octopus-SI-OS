use std::fs::{self, File};
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use anyhow::{Context, Result, ensure};
use octopus_protocol::AgentMemory;
use sha2::{Digest, Sha256};

const LIMIT: usize = 16 * 1024;

pub struct MemoryFiles {
    root: PathBuf,
    writes: Mutex<()>,
}

impl MemoryFiles {
    pub fn new(root: PathBuf) -> Self {
        Self {
            root,
            writes: Mutex::new(()),
        }
    }

    fn path(&self, agent: &str) -> Result<PathBuf> {
        ensure!(agent == "octopus" || crate::uuid(agent), "Invalid Agent ID");
        Ok(self.root.join(agent).join("MEMORY.md"))
    }

    pub fn read(&self, agent: &str) -> Result<AgentMemory> {
        let mut text = String::new();
        match File::open(self.path(agent)?) {
            Ok(file) => {
                file.take(LIMIT as u64 + 1).read_to_string(&mut text)?;
                ensure!(text.len() <= LIMIT, "Memory exceeds 16 KiB");
            }
            Err(err) if err.kind() == ErrorKind::NotFound => {}
            Err(err) => return Err(err.into()),
        }
        Ok(document(text))
    }

    pub fn edit(&self, agent: &str, revision: &str, text: String) -> Result<AgentMemory> {
        let _lock = self
            .writes
            .lock()
            .map_err(|_| anyhow::anyhow!("Memory lock lost"))?;
        let current = self.read(agent)?;
        if current.text == text {
            return Ok(current);
        }
        ensure!(
            current.revision == revision,
            "Memory changed. Reopen the memory file before saving."
        );
        self.write(&self.path(agent)?, text)
    }

    pub fn remember(&self, agent: &str, note: &str) -> Result<()> {
        ensure!(!note.is_empty(), "Enter a note to remember");
        let _lock = self
            .writes
            .lock()
            .map_err(|_| anyhow::anyhow!("Memory lock lost"))?;
        let mut text = self.read(agent)?.text;
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        text.push_str("- ");
        text.push_str(note);
        text.push('\n');
        self.write(&self.path(agent)?, text)?;
        Ok(())
    }

    fn write(&self, path: &Path, text: String) -> Result<AgentMemory> {
        ensure!(text.len() <= LIMIT, "Memory exceeds 16 KiB");
        let parent = path.parent().context("Invalid memory directory")?;
        fs::create_dir_all(parent)?;
        let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
        tmp.write_all(text.as_bytes())?;
        tmp.as_file().sync_all()?;
        tmp.persist(path)?;
        File::open(parent)?.sync_all()?;
        Ok(document(text))
    }
}

fn document(text: String) -> AgentMemory {
    AgentMemory {
        revision: format!("{:x}", Sha256::digest(text.as_bytes())),
        text,
    }
}
