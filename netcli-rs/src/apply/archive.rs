//! Earlier configurations, for `rollback`, `compare` and the commit log.
use super::{since_1970, System, R};
use crate::config::tree::Node;
use crate::config::{file, text};
use crate::system::disk::at;
use std::fs;
use std::path::PathBuf;

/// How a revision came about.
#[derive(Debug, PartialEq)]
pub struct Origin {
    /// Seconds since 1970.
    pub time: u64,
    pub user: String,
    /// `cli`, `init` or `boot`; `other` if it was there before.
    pub via: String,
    pub comment: String,
}

impl Origin {
    /// Before the first line of an archived revision, where it is a comment.
    const START: &'static str = "// commit ";

    fn line(&self) -> String {
        let (time, user, via) = (self.time, &self.user, &self.via);
        format!("{}{time} {user} {via} {}\n", Self::START, self.comment)
    }

    fn parse(line: &str) -> Option<Origin> {
        let mut words = line.strip_prefix(Self::START)?.splitn(4, ' ');
        Some(Origin {
            time: words.next()?.parse().ok()?,
            user: words.next()?.into(),
            via: words.next()?.into(),
            comment: words.next()?.into(),
        })
    }
}

pub(super) const KEEP_REVISIONS: usize = 20;

impl System<'_> {
    /// Archived revisions, newest first. The newest one is the running tree,
    /// see `is_archived`.
    pub(super) fn revisions(&self) -> Vec<(u64, PathBuf)> {
        let mut found: Vec<(u64, PathBuf)> = fs::read_dir(self.paths().archive())
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| Some((e.file_name().to_str()?.parse().ok()?, e.path())))
            .collect();
        found.sort_by(|a, b| b.cmp(a));
        found
    }

    /// Whether `tree` is the newest revision. Not so before the first commit
    /// and with the archive of an older version of NetCLI.
    pub(super) fn is_archived(&self, tree: &Node) -> bool {
        let newest = self.revisions().into_iter().next();
        newest.is_some_and(|(_, path)| file::load(self.schemas(), &path).as_ref() == Ok(tree))
    }

    /// The tree before the last `n` commits; 0 is the running one.
    pub fn revision(&self, n: usize) -> R<Node> {
        let running = self.running()?;
        if n == 0 {
            return Ok(running);
        }
        let skip = usize::from(!self.is_archived(&running));
        match self.revisions().get(n - skip) {
            Some((_, path)) => file::load(self.schemas(), path),
            None => Err(format!("There is no configuration {n} commit(s) back")),
        }
    }

    /// Who made each revision, from the running one back. `None` if that is
    /// not known.
    pub fn history(&self) -> R<Vec<Option<Origin>>> {
        let unknown = !self.is_archived(&self.running()?);
        let known = self.revisions().into_iter().map(|(_, path)| {
            let text = fs::read_to_string(path).ok()?;
            Origin::parse(text.lines().next()?)
        });
        Ok(unknown.then_some(None).into_iter().chain(known).collect())
    }

    /// Keeps a tree for `rollback` and drops the oldest.
    pub(super) fn archive(&self, tree: &Node, via: &str, comment: &str) -> R<PathBuf> {
        let revisions = self.revisions();
        let next = revisions.first().map_or(1, |(n, _)| n + 1);
        let dir = self.paths().archive();
        at(&dir, fs::create_dir_all(&dir))?;
        let path = dir.join(format!("{next:06}"));
        let origin = Origin {
            time: since_1970().as_secs(),
            user: std::env::var("USER").unwrap_or_else(|_| "root".into()),
            via: via.into(),
            comment: comment.into(),
        };
        let text = format!("{}{}", origin.line(), text::to_text(self.schemas(), tree));
        at(&path, file::replace(&path, text.as_bytes(), 0o600))?;
        for (_, old) in revisions.iter().skip(KEEP_REVISIONS) {
            let _ = fs::remove_file(old);
        }
        Ok(path)
    }
}
