//! A disk made of plain data. A copy of all of it costs nothing, because copies share what is the same in both, so a
//! test can keep the disk of every moment of a run.
use crate::sys::{Found, Kind};
use std::collections::BTreeMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::sync::Arc;

type Kids = BTreeMap<Arc<str>, Node>;

#[derive(Clone, Debug)]
pub enum What {
    Folder(Arc<Kids>),
    File(Arc<str>),
    Link(Arc<str>),
}

#[derive(Clone, Debug)]
pub struct Node {
    pub what: What,
    pub changed: (i64, i64),
    pub ino: u64,
    pub mode: u32,
    pub locked: bool,
}

/// One change of the disk. Nothing can happen in the middle of it.
#[derive(Clone, Debug)]
pub enum Op {
    /// Writes a file from its start, in the place of what it said before.
    Put(PathBuf, Arc<str>, Option<u32>),
    Dirs(PathBuf),
    /// Removes one file, one link or one empty folder.
    Drop(PathBuf),
    Move(PathBuf, PathBuf),
    Swap(PathBuf, PathBuf),
    /// One piece of a copy: the thing itself, and a folder without what is in it.
    Piece(PathBuf, Node),
    Link(Arc<str>, PathBuf),
    /// Takes the lock off, and lets its owner change it.
    Free(PathBuf),
}

#[derive(Clone, Debug)]
pub struct Disk {
    root: Node,
    next: u64,
    /// Counts the changes, so that no two of them have the same time.
    pub ticks: i64,
    pub now: i64,
    /// Folders that are on a disk of their own.
    pub far: Arc<Vec<PathBuf>>,
}

fn no<T>(kind: ErrorKind) -> io::Result<T> {
    Err(kind.into())
}

/// A folder says itself where it is, so one that may not be changed can't go into another folder.
fn can_leave(node: &Node, from: &[Arc<str>], to: &[Arc<str>]) -> bool {
    node.kids().is_none() || node.may(0o200) || from[..from.len() - 1] == to[..to.len() - 1]
}

impl Node {
    fn kids(&self) -> Option<&Kids> {
        if let What::Folder(kids) = &self.what { Some(kids) } else { None }
    }
    fn kids_mut(&mut self) -> &mut Kids {
        let What::Folder(kids) = &mut self.what else { panic!("not a folder") };
        Arc::make_mut(kids)
    }
    fn may(&self, bits: u32) -> bool {
        self.mode & bits == bits && (bits & 0o200 == 0 || !self.locked)
    }
    /// The same without what is in it.
    pub fn bare(&self) -> Node {
        Node { what: if self.kids().is_some() { What::Folder(Arc::default()) } else { self.what.clone() }, ..self.clone() }
    }
}

/// Where a name leads: the place without links, and what is there.
struct Spot<'a> {
    place: Vec<Arc<str>>,
    node: Option<&'a Node>,
}

impl Spot<'_> {
    fn path(&self) -> PathBuf {
        Path::new("/").join(self.place.iter().map(|n| &**n).collect::<PathBuf>())
    }
}

impl Hash for Node {
    /// All the program can see but the time and the number, which are never the same twice.
    fn hash<H: Hasher>(&self, h: &mut H) {
        (self.mode, self.locked).hash(h);
        match &self.what {
            What::Folder(kids) => kids.hash(h),
            What::File(text) => (1, text).hash(h),
            What::Link(to) => (2, to).hash(h),
        }
    }
}

impl Disk {
    /// The same for every disk with the same things in it.
    pub fn number_of_all(&self) -> u64 {
        let mut h = DefaultHasher::new();
        (&self.root, self.now, &self.far).hash(&mut h);
        h.finish()
    }

    pub fn new(now: i64) -> Disk {
        let root = Node { what: What::Folder(Arc::default()), changed: (now, 0), ino: 2, mode: 0o755, locked: false };
        Disk { root, next: 3, ticks: 0, now, far: Arc::default() }
    }

    fn spot(&self, path: &Path, through_last: bool) -> io::Result<Spot<'_>> {
        let words = |p: &Path| p.components().rev().map(|c| c.as_os_str().to_str().unwrap().into()).collect::<Vec<Arc<str>>>();
        let mut todo = words(path);
        let mut place: Vec<Arc<str>> = Vec::new();
        let mut nodes = vec![&self.root];
        let mut links = 0;
        while let Some(name) = todo.pop() {
            match &*name {
                "/" => (place.clear(), nodes.truncate(1)).0,
                "." => {}
                ".." => (place.pop(), nodes.truncate(nodes.len().max(2) - 1)).1,
                _ => {
                    let above = *nodes.last().unwrap();
                    let Some(kids) = above.kids() else { return no(ErrorKind::NotADirectory) };
                    if !above.may(0o100) {
                        return no(ErrorKind::PermissionDenied);
                    }
                    match kids.get(&name) {
                        None if todo.is_empty() => {
                            place.push(name);
                            return Ok(Spot { place, node: None });
                        }
                        None => return no(ErrorKind::NotFound),
                        Some(Node { what: What::Link(to), .. }) if through_last || !todo.is_empty() => {
                            links += 1;
                            if links > 30 {
                                return Err(io::Error::from_raw_os_error(libc::ELOOP));
                            }
                            todo.extend(words(Path::new(&**to)));
                        }
                        Some(node) => (place.push(name), nodes.push(node)).0,
                    }
                }
            }
        }
        Ok(Spot { place, node: nodes.last().copied() })
    }

    /// The same for a place without links on the way, which is nearly every one. Nothing when it takes the long way.
    fn straight(&self, path: &Path, through_last: bool) -> Option<io::Result<Option<&Node>>> {
        let mut names = path.to_str().unwrap().strip_prefix('/')?.split('/').filter(|n| !n.is_empty() && *n != ".").peekable();
        let mut node = &self.root;
        while let Some(name) = names.next() {
            let kids = match &node.what {
                _ if name == ".." => return None,
                What::Folder(_) if !node.may(0o100) => return Some(no(ErrorKind::PermissionDenied)),
                What::Folder(kids) => kids,
                _ => return Some(no(ErrorKind::NotADirectory)),
            };
            node = match kids.get(name) {
                None if names.peek().is_none() => return Some(Ok(None)),
                None => return Some(no(ErrorKind::NotFound)),
                Some(Node { what: What::Link(_), .. }) if through_last || names.peek().is_some() => return None,
                Some(node) => node,
            };
        }
        Some(Ok(Some(node)))
    }

    fn at_mut(&mut self, place: &[Arc<str>]) -> &mut Node {
        place.iter().fold(&mut self.root, |node, name| node.kids_mut().get_mut(name).unwrap())
    }

    /// Whether nothing at all has changed, by the thing that holds everything else.
    pub fn same_as(&self, other: &Disk) -> bool {
        match (&self.root.what, &other.root.what) {
            (What::Folder(a), What::Folder(b)) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }

    /// The thing at a place, for a test that sets something up.
    pub fn node_mut(&mut self, path: &Path) -> &mut Node {
        let place = self.spot(path, true).unwrap().place;
        self.at_mut(&place)
    }

    fn number(&self, spot: &Spot) -> u64 {
        let path = spot.path();
        self.far.iter().position(|f| path.starts_with(f)).map_or(1, |i| i as u64 + 2)
    }

    pub fn node(&self, path: &Path, through_last: bool) -> io::Result<&Node> {
        let node = self.straight(path, through_last).unwrap_or_else(|| self.spot(path, through_last).map(|s| s.node))?;
        node.ok_or_else(|| ErrorKind::NotFound.into())
    }

    pub fn found(&self, path: &Path, through_last: bool) -> io::Result<Found> {
        let n = self.node(path, through_last)?;
        let (kind, size) = match &n.what {
            What::Folder(kids) => (Kind::Folder, 64 + 32 * kids.len() as u64),
            What::File(text) => (Kind::File, text.len() as u64),
            What::Link(to) => (Kind::Link, to.len() as u64),
        };
        let disk = if self.far.is_empty() { 1 } else { self.number(&self.spot(path, through_last)?) };
        Ok(Found { kind, size, changed: n.changed, ino: n.ino, disk, mode: n.mode, locked: n.locked })
    }

    pub fn read(&self, path: &Path) -> io::Result<Arc<str>> {
        match self.node(path, true)? {
            n if !n.may(0o400) => no(ErrorKind::PermissionDenied),
            Node { what: What::File(text), .. } => Ok(text.clone()),
            _ => no(ErrorKind::IsADirectory),
        }
    }

    pub fn list(&self, path: &Path) -> io::Result<Vec<Arc<str>>> {
        let n = self.node(path, true)?;
        match n.kids() {
            None => no(ErrorKind::NotADirectory),
            Some(_) if !n.may(0o400) => no(ErrorKind::PermissionDenied),
            Some(kids) => Ok(kids.keys().cloned().collect()),
        }
    }

    pub fn real(&self, path: &Path) -> io::Result<PathBuf> {
        let spot = self.spot(path, true)?;
        if spot.node.is_some() { Ok(spot.path()) } else { no(ErrorKind::NotFound) }
    }

    fn insert(&mut self, place: &[Arc<str>], node: Node) {
        let (name, above) = place.split_last().unwrap();
        let changed = (self.now, self.ticks);
        let above = self.at_mut(above);
        above.changed = changed;
        above.kids_mut().insert(name.clone(), node);
    }

    fn take(&mut self, place: &[Arc<str>]) -> Node {
        let (name, above) = place.split_last().unwrap();
        let changed = (self.now, self.ticks);
        let above = self.at_mut(above);
        above.changed = changed;
        above.kids_mut().remove(name).unwrap()
    }

    fn may_change_above(&self, place: &[Arc<str>]) -> bool {
        let mut node = &self.root;
        for name in &place[..place.len() - 1] {
            node = &node.kids().unwrap()[name];
        }
        node.may(0o300)
    }

    fn fresh(&mut self, what: What, mode: u32) -> Node {
        self.next += 1;
        Node { what, changed: (self.now, self.ticks), ino: self.next, mode, locked: false }
    }

    fn dir(&mut self, path: &Path) -> io::Result<()> {
        let spot = self.spot(path, false)?;
        let (place, there) = (spot.place, spot.node.is_some());
        if there || place.is_empty() {
            return no(ErrorKind::AlreadyExists);
        }
        if !self.may_change_above(&place) {
            return no(ErrorKind::PermissionDenied);
        }
        let node = self.fresh(What::Folder(Arc::default()), 0o755);
        self.insert(&place, node);
        Ok(())
    }

    /// In the order of `fs::create_dir_all`, which decides what it says when a link is in the way.
    fn dirs(&mut self, path: &Path) -> io::Result<()> {
        let is_dir = |d: &Disk| d.node(path, true).is_ok_and(|n| n.kids().is_some());
        match self.dir(path) {
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Err(_) if is_dir(self) => return Ok(()),
            said => return said,
        }
        self.dirs(path.parent().unwrap())?;
        self.dir(path)
    }

    pub fn apply(&mut self, op: &Op) -> io::Result<()> {
        self.ticks += 1;
        let changed = (self.now, self.ticks);
        match op {
            Op::Put(path, text, mode) => {
                let spot = self.spot(path, true)?;
                let (place, old) = (spot.place, spot.node.cloned());
                match old {
                    Some(n) if n.kids().is_some() => return no(ErrorKind::IsADirectory),
                    Some(n) if !n.may(0o200) => return no(ErrorKind::PermissionDenied),
                    Some(_) => {
                        let n = self.at_mut(&place);
                        (n.what, n.changed) = (What::File(text.clone()), changed);
                        n.mode = mode.unwrap_or(n.mode);
                    }
                    None if !self.may_change_above(&place) => return no(ErrorKind::PermissionDenied),
                    None => {
                        let node = self.fresh(What::File(text.clone()), mode.unwrap_or(0o644));
                        self.insert(&place, node);
                    }
                }
            }
            Op::Dirs(path) => self.dirs(path)?,
            Op::Drop(path) => {
                let spot = self.spot(path, false)?;
                let Some(node) = spot.node else { return no(ErrorKind::NotFound) };
                if node.locked || !self.may_change_above(&spot.place) {
                    return no(ErrorKind::PermissionDenied);
                }
                if node.kids().is_some_and(|k| !k.is_empty()) {
                    return no(ErrorKind::DirectoryNotEmpty);
                }
                let place = spot.place;
                self.take(&place);
            }
            Op::Move(from, to) => {
                let (a, b) = (self.spot(from, false)?, self.spot(to, false)?);
                let Some(node) = a.node else { return no(ErrorKind::NotFound) };
                if self.number(&a) != self.number(&b) {
                    return no(ErrorKind::CrossesDevices);
                }
                if node.locked || !self.may_change_above(&a.place) || !self.may_change_above(&b.place) {
                    return no(ErrorKind::PermissionDenied);
                }
                if !can_leave(node, &a.place, &b.place) {
                    return no(ErrorKind::PermissionDenied);
                }
                if b.place.len() > a.place.len() && b.place.starts_with(&a.place) {
                    return no(ErrorKind::InvalidInput);
                }
                match (node.kids(), b.node.map(|n| (n, n.kids()))) {
                    (_, Some((there, _))) if there.locked => return no(ErrorKind::PermissionDenied),
                    (Some(_), Some((_, Some(kids)))) if !kids.is_empty() && a.place != b.place => return no(ErrorKind::DirectoryNotEmpty),
                    (Some(_), Some((_, None))) => return no(ErrorKind::NotADirectory),
                    (None, Some((_, Some(_)))) => return no(ErrorKind::IsADirectory),
                    _ => {}
                }
                let (a, b) = (a.place, b.place);
                let node = self.take(&a);
                self.insert(&b, node);
            }
            Op::Swap(from, to) => {
                let (a, b) = (self.spot(from, false)?, self.spot(to, false)?);
                let (Some(x), Some(y)) = (a.node, b.node) else { return no(ErrorKind::NotFound) };
                if self.number(&a) != self.number(&b) {
                    return no(ErrorKind::CrossesDevices);
                }
                if x.locked || y.locked || !self.may_change_above(&a.place) || !self.may_change_above(&b.place) {
                    return no(ErrorKind::PermissionDenied);
                }
                if !can_leave(x, &a.place, &b.place) || !can_leave(y, &b.place, &a.place) {
                    return no(ErrorKind::PermissionDenied);
                }
                let (a, b) = (a.place, b.place);
                // Through a link, two names can be one place, or one of them can lie in the other.
                if a == b {
                    return Ok(());
                }
                if a.starts_with(&b) || b.starts_with(&a) {
                    return no(ErrorKind::InvalidInput);
                }
                let (x, y) = (self.take(&a), self.take(&b));
                self.insert(&a, y);
                self.insert(&b, x);
            }
            Op::Piece(path, node) => {
                let spot = self.spot(path, false)?;
                if spot.node.is_some() {
                    return no(ErrorKind::AlreadyExists);
                }
                let place = spot.place;
                self.next += 1;
                let node = Node { ino: self.next, ..node.clone() };
                self.insert(&place, node);
            }
            Op::Link(to, path) => {
                let spot = self.spot(path, false)?;
                if spot.node.is_some() {
                    return no(ErrorKind::AlreadyExists);
                }
                if !self.may_change_above(&spot.place) {
                    return no(ErrorKind::PermissionDenied);
                }
                let (place, node) = (spot.place, self.fresh(What::Link(to.clone()), 0o755));
                self.insert(&place, node);
            }
            Op::Free(path) => {
                let place = self.spot(path, false)?.place;
                let n = self.at_mut(&place);
                n.locked = false;
                if n.kids().is_some() {
                    n.mode = 0o700;
                }
            }
        }
        Ok(())
    }
}
