// Copyright (c) 2026 VitruvianSoftware
//
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in
// all copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
// SOFTWARE.

//! The session's task list: Python's `freefall/tasks/__init__.py` (a SQLite
//! table there; plain lists here, since a session's tasks live in memory).
//!
//! A task is active, queued or done; at most one is active. Notes belong to
//! a task (or to none). Ids are never reused.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Active,
    Queued,
    Done,
}

impl Status {
    pub fn as_str(self) -> &'static str {
        match self {
            Status::Active => "active",
            Status::Queued => "queued",
            Status::Done => "done",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Task {
    pub id: i64,
    pub title: String,
    pub status: Status,
}

#[derive(Debug, Default)]
pub struct TaskStore {
    tasks: Vec<Task>,
    /// (note id, task id, text), in the order they were written.
    notes: Vec<(i64, Option<i64>, String)>,
}

impl TaskStore {
    /// `add`: the new task is active when asked, or when none is; queued otherwise.
    pub fn add(&mut self, title: &str, activate: bool) -> Task {
        let status = if activate || self.active().is_none() {
            self.deactivate();
            Status::Active
        } else {
            Status::Queued
        };
        let task = Task {
            id: self.tasks.len() as i64 + 1,
            title: title.to_string(),
            status,
        };
        self.tasks.push(task.clone());
        task
    }

    fn deactivate(&mut self) {
        for t in self.tasks.iter_mut().filter(|t| t.status == Status::Active) {
            t.status = Status::Queued;
        }
    }

    /// `activate`: any known task, done ones too; the active one is queued.
    pub fn activate(&mut self, id: i64) -> Option<Task> {
        self.get(id)?;
        self.deactivate();
        self.set(id, Status::Active)
    }

    pub fn done(&mut self, id: i64) -> Option<Task> {
        self.get(id)?;
        self.set(id, Status::Done)
    }

    fn set(&mut self, id: i64, status: Status) -> Option<Task> {
        let t = self.tasks.iter_mut().find(|t| t.id == id)?;
        t.status = status;
        Some(t.clone())
    }

    pub fn get(&self, id: i64) -> Option<Task> {
        self.tasks.iter().find(|t| t.id == id).cloned()
    }

    pub fn active(&self) -> Option<Task> {
        self.tasks
            .iter()
            .find(|t| t.status == Status::Active)
            .cloned()
    }

    /// Every task, by id.
    pub fn list(&self) -> &[Task] {
        &self.tasks
    }

    /// `note_for`: a note for this task, or for none. As written: notes stay
    /// in this process and go only to the app that asked for the task (typed
    /// text is scrubbed where it is logged or saved).
    pub fn note_for(&mut self, task: Option<i64>, text: &str) {
        let id = self.notes.len() as i64 + 1;
        self.notes.push((id, task, text.to_string()));
    }

    /// The task's last `limit` notes, oldest first.
    pub fn notes(&self, task: i64, limit: usize) -> Vec<String> {
        let all: Vec<&String> = self
            .notes
            .iter()
            .filter(|n| n.1 == Some(task))
            .map(|n| &n.2)
            .collect();
        all[all.len().saturating_sub(limit)..]
            .iter()
            .map(|s| s.to_string())
            .collect()
    }

    /// Notes written after `since`: (note id, task id).
    pub fn note_targets_since(&self, since: i64) -> Vec<(i64, Option<i64>)> {
        self.notes
            .iter()
            .filter(|n| n.0 > since)
            .map(|n| (n.0, n.1))
            .collect()
    }

    /// `#id [status] title` for every task not done, or "none".
    pub fn summary(&self) -> String {
        let lines: Vec<String> = self
            .tasks
            .iter()
            .filter(|t| t.status != Status::Done)
            .map(|t| format!("#{} [{}] {}", t.id, t.status.as_str(), t.title))
            .collect();
        if lines.is_empty() {
            "none".into()
        } else {
            lines.join("\n")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_task_is_active_and_activating_queues_the_other() {
        let mut s = TaskStore::default();
        assert_eq!(s.add("first", true).status, Status::Active);
        assert_eq!(s.add("second", false).status, Status::Queued);
        assert_eq!(s.activate(2).unwrap().status, Status::Active);
        assert_eq!(s.get(1).unwrap().status, Status::Queued);
        assert_eq!(s.summary(), "#1 [queued] first\n#2 [active] second");
        assert!(s.activate(9).is_none());
        assert!(s.done(9).is_none());
        s.done(1);
        assert_eq!(s.summary(), "#2 [active] second");
    }

    #[test]
    fn a_task_added_with_none_active_becomes_active() {
        let mut s = TaskStore::default();
        s.add("first", true);
        s.done(1);
        assert_eq!(s.add("second", false).status, Status::Active);
    }

    #[test]
    fn notes_keep_their_task_and_order() {
        let mut s = TaskStore::default();
        s.add("t", true);
        for i in 0..12 {
            s.note_for(Some(1), &format!("n{i}"));
        }
        s.note_for(None, "loose");
        assert_eq!(s.notes(1, 10).first().unwrap(), "n2");
        assert_eq!(s.notes(1, 10).len(), 10);
        assert_eq!(s.note_targets_since(12), vec![(13, None)]);
    }
}
