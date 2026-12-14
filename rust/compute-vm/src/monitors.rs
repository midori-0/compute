//! Monitors' pictures. A monitor wall's picture lives here, not in any one
//! computer: every computer on the wall's cable network draws on the same picture, and it
//! stays after their programs stop, until the wall changes shape (which gives it a new ID)
//! or the VM restarts.
//!
//! A picture is encoded as a computer screen is, and sent as [`msg::MONITOR`] messages to
//! Minecraft, which passes them to the players looking at the wall. While nobody looks,
//! nothing is encoded: the next picture sent is whole.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard};

use compute_protocol::msg;
use compute_protocol::ring::Record;
use tokio::sync::mpsc;

use crate::bridge::Outgoing;
use crate::screen::Screen;

/// A monitor wall's picture, and who is looking at it.
#[derive(Default)]
pub struct Monitor {
    /// Made at the wall's size when a program first draws.
    screen: Option<Screen>,
    /// Players looking at the wall now, as Minecraft last said.
    pub viewers: u32,
    /// The next picture sent must be whole: a player just started looking, or the picture
    /// changed while nobody looked.
    keyframe: bool,
}

impl Monitor {
    /// The picture, if anything has been drawn on this wall yet.
    pub fn screen_ref(&self) -> Option<&Screen> {
        self.screen.as_ref()
    }

    /// The picture, made `width` by `height` (with text `line_height` pixels high) if
    /// nothing has been drawn yet.
    pub fn screen(&mut self, width: u32, height: u32, line_height: u32) -> &mut Screen {
        self.screen
            .get_or_insert_with(|| Screen::new(width as usize, height as usize, line_height))
    }

    /// Sends what changed for the players looking, or keeps it to send whole once someone
    /// looks. `full` sends the whole picture. Returns whether anything was sent.
    pub async fn flush(&mut self, id: u32, out: &mpsc::Sender<Outgoing>, full: bool) -> bool {
        let Some(screen) = &mut self.screen else {
            return false;
        };
        if self.viewers == 0 {
            if screen.is_dirty() {
                screen.forget_changes();
                self.keyframe = true;
            }
            return false;
        }
        // Taken first, so a whole picture sent for a new viewer also settles it.
        let full = std::mem::take(&mut self.keyframe) || full;
        let payloads = screen.encode(full);
        let sent = !payloads.is_empty();
        for payload in payloads {
            let record = Record {
                kind: msg::MONITOR,
                computer: id,
                call: 0,
            };
            // Fails only while the VM shuts down, when nothing can be sent anyway.
            let _ = out.send(Outgoing { record, payload }).await;
        }
        sent
    }
}

/// One wall's picture. Locked across sending, so its updates go out in the order they
/// were encoded, whichever computer encodes them.
pub type SharedMonitor = Arc<tokio::sync::Mutex<Monitor>>;

/// Every monitor wall's picture, by the wall's ID.
#[derive(Clone, Default)]
pub struct Monitors {
    walls: Arc<Mutex<Walls>>,
}

/// Maximum gone wall IDs remembered to ignore late draws from computers that haven't yet
/// processed `DEVICES`. Oldest IDs are evicted once this cap is reached.
const MAX_GONE: usize = 4096;

#[derive(Default)]
struct Walls {
    pictures: HashMap<u32, SharedMonitor>,
    /// Walls Minecraft said are gone. It never reuses their IDs while the VM runs, so a
    /// program drawing on one before it hears of the change can't bring it back.
    gone: HashSet<u32>,
    gone_order: VecDeque<u32>,
}

impl Monitors {
    /// Wall `id`'s picture, made empty if it is new, or None if the wall is gone.
    pub fn get(&self, id: u32) -> Option<SharedMonitor> {
        let mut walls = self.lock();
        if walls.gone.contains(&id) {
            return None;
        }
        Some(walls.pictures.entry(id).or_default().clone())
    }

    /// Wall `id`'s existing picture, if it has been created and is not gone (without
    /// allocating an entry for a wall nobody has drawn on).
    pub fn get_existing(&self, id: u32) -> Option<SharedMonitor> {
        let walls = self.lock();
        if walls.gone.contains(&id) {
            return None;
        }
        walls.pictures.get(&id).cloned()
    }

    /// Forgets wall `id`: it was broken or changed shape.
    pub fn remove(&self, id: u32) {
        let mut walls = self.lock();
        walls.pictures.remove(&id);
        if walls.gone.insert(id) {
            walls.gone_order.push_back(id);
            while walls.gone_order.len() > MAX_GONE {
                if let Some(old) = walls.gone_order.pop_front() {
                    walls.gone.remove(&old);
                }
            }
        }
    }

    fn lock(&self) -> MutexGuard<'_, Walls> {
        self.walls.lock().unwrap_or_else(|e| e.into_inner())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn sent(rx: &mut mpsc::Receiver<Outgoing>) -> Vec<Outgoing> {
        let mut out = Vec::new();
        while let Ok(m) = rx.try_recv() {
            out.push(m);
        }
        out
    }

    #[tokio::test]
    async fn pictures_go_only_to_viewers_and_start_whole() {
        let (tx, mut rx) = mpsc::channel(64);
        let monitors = Monitors::default();
        let wall = monitors.get(7).unwrap();
        let mut m = wall.lock().await;
        m.screen(64, 32, 6).fill_rect(0, 0, 8, 8, 0xFF0000);
        m.flush(7, &tx, false).await;
        assert!(
            sent(&mut rx).await.is_empty(),
            "nobody looks, so nothing is sent"
        );

        m.viewers = 1;
        m.screen(64, 32, 6).fill_rect(8, 0, 8, 8, 0x00FF00);
        m.flush(7, &tx, false).await;
        let first = sent(&mut rx).await;
        assert_eq!(first.len(), 1);
        assert_eq!(
            (first[0].record.kind, first[0].record.computer),
            (msg::MONITOR, 7)
        );
        // Whole, as the picture changed while nobody looked: it starts with RESET and has
        // both squares.
        assert_eq!(first[0].payload[4], msg::screen::RESET);

        m.screen(64, 32, 6).fill_rect(0, 8, 8, 8, 0x0000FF);
        m.flush(7, &tx, false).await;
        let next = sent(&mut rx).await;
        assert_eq!(next.len(), 1);
        assert!(
            next[0].payload.len() < first[0].payload.len(),
            "only the change goes"
        );
        drop(m);
        monitors.remove(7);
        assert!(monitors.get(7).is_none(), "a gone wall stays gone");
        assert!(Arc::ptr_eq(
            &monitors.get(8).unwrap(),
            &monitors.get(8).unwrap()
        ));
    }
}
