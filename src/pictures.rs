//! Screenshots read and written away from the window's thread, so that a
//! large one holds up neither the game nor a page.
use crate::{
    host::{load_png, save_screenshot},
    scene::Scene,
    tube,
    ui::Photo,
};
use pop1mac::{preferences::Filter, screen::HEIGHT};
use std::{
    path::PathBuf,
    sync::{
        Arc, Condvar, Mutex, MutexGuard, PoisonError,
        mpsc::{Receiver, Sender, channel},
    },
    thread::JoinHandle,
    time::SystemTime,
};

/// A file as it was when it was listed.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Key {
    pub path: PathBuf,
    pub modified: SystemTime,
    pub bytes: u64,
}

/// A picture asked for.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Wanted {
    pub key: Key,
    /// The box it is shown small in.
    pub cell: (i32, i32),
    /// The box it is also shown large in.
    pub large: Option<(i32, i32)>,
}

pub struct Picture {
    pub width: usize,
    pub height: usize,
    /// No taller than the game's own picture: enough for a list, and quick
    /// to draw.
    pub small: Photo,
    /// The whole picture, if it was asked for and is larger.
    pub full: Option<Photo>,
}

/// What became of a file: its picture, or None when it cannot be read.
pub type Read = (Key, Option<Picture>);

/// The size of a picture fitted in a box, keeping its shape.
pub fn fitted((pw, ph): (usize, usize), (width, height): (i32, i32)) -> (i32, i32) {
    let (pw, ph) = (pw as i32, ph as i32);
    if pw * height > ph * width {
        (width, (ph * width / pw).max(1))
    } else {
        ((pw * height / ph).max(1), height)
    }
}

/// Have the copy the page needs ready before it draws the picture.
fn prepare(photo: &Photo, room: (i32, i32)) {
    let (width, height) = fitted((photo.width, photo.height), room);
    photo.reduced_kept(width as usize, height as usize);
}

fn read(wanted: &Wanted) -> Option<Picture> {
    let (width, height, rgb) = load_png(&wanted.key.path)?;
    let whole = Photo::new(width, height, rgb);
    // A 2x to 4x screenshot comes back to the game's own pixels.
    let times = height.div_ceil(HEIGHT);
    let (small, full) = if times > 1 {
        let (w, h) = ((width / times).max(1), (height / times).max(1));
        let small = Photo::new(w, h, whole.reduced(w, h));
        (small, wanted.large.map(|_| whole))
    } else {
        (whole, None)
    };
    prepare(&small, wanted.cell);
    if let Some(room) = wanted.large {
        prepare(full.as_ref().unwrap_or(&small), room);
    }
    Some(Picture {
        width,
        height,
        small,
        full,
    })
}

#[derive(Default)]
struct Queue {
    /// The next to read comes first.
    wanted: Vec<Wanted>,
    reading: Option<Wanted>,
    closed: bool,
}

#[derive(Default)]
struct Shared {
    queue: Mutex<Queue>,
    changed: Condvar,
}

impl Shared {
    fn queue(&self) -> MutexGuard<'_, Queue> {
        self.queue.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Reads the pictures a page shows, the first asked for first.
pub struct Reader {
    shared: Arc<Shared>,
    done: Receiver<Read>,
}

impl Reader {
    pub fn new() -> Self {
        let shared = Arc::new(Shared::default());
        let (send, done) = channel();
        let queue = shared.clone();
        std::thread::spawn(move || Self::work(&queue, &send));
        Self { shared, done }
    }

    fn work(shared: &Shared, done: &Sender<Read>) {
        loop {
            let mut queue = shared.queue();
            queue.reading = None;
            while queue.wanted.is_empty() && !queue.closed {
                queue = shared
                    .changed
                    .wait(queue)
                    .unwrap_or_else(PoisonError::into_inner);
            }
            if queue.closed {
                return;
            }
            let next = queue.wanted.remove(0);
            queue.reading = Some(next.clone());
            drop(queue);
            let picture = read(&next);
            if done.send((next.key, picture)).is_err() {
                return;
            }
        }
    }

    /// Ask for these, the first first, and for nothing asked before.
    pub fn want(&self, mut wanted: Vec<Wanted>) {
        let mut queue = self.shared.queue();
        wanted.retain(|one| queue.reading.as_ref() != Some(one));
        let idle = wanted.is_empty();
        queue.wanted = wanted;
        drop(queue);
        if !idle {
            self.shared.changed.notify_one();
        }
    }

    /// The next picture that is ready, if any.
    pub fn next(&self) -> Option<Read> {
        self.done.try_recv().ok()
    }

    /// The same, waiting for it. None when nothing more was asked for.
    #[cfg(test)]
    pub fn wait(&self) -> Option<Read> {
        loop {
            let queue = self.shared.queue();
            let busy = !queue.wanted.is_empty() || queue.reading.is_some();
            drop(queue);
            let read = self
                .done
                .recv_timeout(std::time::Duration::from_millis(20))
                .ok();
            if read.is_some() || !busy {
                return read;
            }
        }
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        self.shared.queue().closed = true;
        self.shared.changed.notify_one();
    }
}

/// What a screenshot shows.
pub enum Shot {
    /// To be put together at the size asked for.
    Scene(Scene),
    /// A page already drawn at that size, four bytes to a pixel.
    Drawn(Vec<u8>),
}

/// A screenshot to write.
pub struct Job {
    pub folder: PathBuf,
    pub shot: Shot,
    /// Its size in multiples of the game's 400 lines.
    pub scale: usize,
    /// What it is shown with, worked out for that size: a larger one shows
    /// more of a tube.
    pub filter: Filter,
}

impl Job {
    fn write(self) -> Result<String, String> {
        let scale = self.scale.clamp(1, 4);
        let height = HEIGHT * scale;
        let rgb = match self.shot {
            Shot::Scene(scene) => scene.picture(scale, self.filter),
            Shot::Drawn(mut rgba) => {
                if let Some(tube) = tube::of(self.filter) {
                    let across = rgba.len() / (height * 4);
                    tube::cover(&mut rgba, across, tube, height);
                }
                let pixels = rgba.as_chunks::<4>().0.iter();
                pixels.flat_map(|&[r, g, b, _]| [r, g, b]).collect()
            }
        };
        let width = rgb.len() / (height * 3);
        save_screenshot(&self.folder, rgb, width)
    }
}

/// Writes screenshots one after another, in the order they were taken.
pub struct Writer {
    jobs: Option<Sender<Job>>,
    done: Receiver<Result<String, String>>,
    thread: Option<JoinHandle<()>>,
}

impl Writer {
    pub fn new() -> Self {
        let (jobs, taken) = channel::<Job>();
        let (send, done) = channel();
        let thread = std::thread::spawn(move || {
            for job in taken {
                if send.send(job.write()).is_err() {
                    return;
                }
            }
        });
        Self {
            jobs: Some(jobs),
            done,
            thread: Some(thread),
        }
    }

    pub fn save(&self, job: Job) {
        if let Some(jobs) = &self.jobs {
            let _ = jobs.send(job);
        }
    }

    /// The name of the next screenshot written, or what went wrong.
    pub fn saved(&self) -> Option<Result<String, String>> {
        self.done.try_recv().ok()
    }
}

/// Leaving the game waits for the screenshots just taken.
impl Drop for Writer {
    fn drop(&mut self) {
        self.jobs = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::enlarged;
    use pop1mac::screen::WIDTH;

    const CELL: (i32, i32) = (96, 60);

    fn wanted(path: PathBuf, large: Option<(i32, i32)>) -> Wanted {
        let key = Key {
            path,
            modified: SystemTime::UNIX_EPOCH,
            bytes: 0,
        };
        Wanted {
            key,
            cell: CELL,
            large,
        }
    }

    #[test]
    fn large_pictures_come_small_and_whole_only_when_asked_for() {
        let dir = tempfile::tempdir().unwrap();
        let rgb: Vec<u8> = (0..WIDTH * HEIGHT * 3)
            .map(|i| (i / 7 % 251) as u8)
            .collect();
        let shot = |scale| {
            let picture = Scene::plain(rgb.clone()).picture(scale, Filter::Sharp);
            dir.path()
                .join(save_screenshot(dir.path(), picture, WIDTH * scale).unwrap())
        };
        let (one, three) = (shot(1), shot(3));
        std::fs::write(dir.path().join("broken.png"), "no picture").unwrap();
        let reader = Reader::new();
        reader.want(vec![
            wanted(three.clone(), Some((344, 215))),
            wanted(one, None),
            wanted(three, None),
            wanted(dir.path().join("broken.png"), None),
        ]);
        let read = || reader.wait().unwrap().1;
        let large = read().unwrap();
        assert_eq!((large.width, large.height), (WIDTH * 3, HEIGHT * 3));
        // Three times larger, it comes back to the game's own pixels.
        assert_eq!((large.small.width, large.small.height), (WIDTH, HEIGHT));
        assert_eq!(large.small.rgb[..], rgb[..]);
        assert_eq!(large.full.unwrap().width, WIDTH * 3);
        // One no larger than the game's is whole already.
        let same = read().unwrap();
        assert_eq!((same.small.width, same.full.is_none()), (WIDTH, true));
        assert!(read().unwrap().full.is_none());
        assert!(read().is_none());
        assert!(reader.wait().is_none() && reader.next().is_none());
    }

    #[test]
    fn a_screenshot_is_plain_unless_a_tube_is_asked_for() {
        let dir = tempfile::tempdir().unwrap();
        let rgb: Vec<u8> = (0..WIDTH * HEIGHT * 3)
            .map(|i| (i / 3 % WIDTH / 3) as u8)
            .collect();
        let shot = |filter, scale| {
            let job = Job {
                folder: dir.path().into(),
                shot: Shot::Scene(Scene::plain(rgb.clone())),
                scale,
                filter,
            };
            let (width, height, pixels) = load_png(&dir.path().join(job.write().unwrap())).unwrap();
            assert_eq!((width, height), (WIDTH * scale, HEIGHT * scale));
            pixels
        };
        let plain = enlarged(&rgb, WIDTH, 2);
        assert!(shot(Filter::Original, 1) == rgb);
        assert!(shot(Filter::Original, 2) == plain && shot(Filter::Sharp, 2) == plain);
        let tubes = [Filter::Macintosh, Filter::Arcade].map(|filter| shot(filter, 2));
        assert!(tubes[0] != plain && tubes[1] != plain && tubes[0] != tubes[1]);
        // What it shows is the same picture, not a brighter or darker one.
        let mean = |rgb: &[u8]| rgb.iter().map(|&v| f64::from(v)).sum::<f64>() / rgb.len() as f64;
        for tube in &tubes {
            let (lit, plain) = (mean(tube), mean(&plain));
            assert!((lit - plain).abs() < 4.0, "{lit} for {plain}");
        }
    }

    #[test]
    fn every_screenshot_taken_is_written_before_the_game_ends() {
        let dir = tempfile::tempdir().unwrap();
        let writer = Writer::new();
        for _ in 0..3 {
            writer.save(Job {
                folder: dir.path().into(),
                shot: Shot::Scene(Scene::plain(vec![9; WIDTH * HEIGHT * 3])),
                scale: 2,
                filter: Filter::Original,
            });
        }
        drop(writer);
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 3);
        for file in std::fs::read_dir(dir.path()).unwrap() {
            let (width, height, _) = load_png(&file.unwrap().path()).unwrap();
            assert_eq!((width, height), (WIDTH * 2, HEIGHT * 2));
        }
    }
}
