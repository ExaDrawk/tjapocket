use super::*;

/// `CSongDict`-style Lua string split: the MAKER field on unescaped commas (`SplitByCommas`).
pub(super) fn split_commas(text: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut current = String::new();
    let mut previous = None;
    for ch in text.chars() {
        if ch == ',' && previous != Some('\\') {
            parts.push(std::mem::take(&mut current));
        } else {
            current.push(ch);
        }
        previous = Some(ch);
    }
    parts.push(current);
    parts
}

pub(super) fn color_from_bits(lua: &Lua, bits: u32) -> Result<Value> {
    let color = LuaColor::new((bits >> 16) as u8, (bits >> 8) as u8, bits as u8, 255);
    color_value(lua, color)
}

pub(super) fn node_color(lua: &Lua, node: &SongNode, index: usize) -> Result<Value> {
    match node.entry.as_ref() {
        Some(entry) => color_from_bits(lua, entry.colors[index]),
        None => Ok(Value::Nil),
    }
}

pub(super) fn truthy(value: &Value) -> bool {
    !matches!(value, Value::Nil | Value::Boolean(false))
}

// ---- tree building (LuaSongList.ReloadSongList and the generation helpers) --------------------

/// Read-only view of what one list build needs.
pub(super) struct Builder<'a> {
    pub(super) lua: &'a Lua,
    pub(super) ctx: &'a Ctx,
    pub(super) opts: &'a ListOptions,
}

/// One entry of the tree that `TreeSongPredicate` gathers (`LuaSongList.TreeEntry`).
pub(super) struct TreeEntry {
    pub(super) entry: Rc<Entry>,
    pub(super) children: Vec<TreeEntry>,
}

impl Builder<'_> {
    fn detached(&self, entry: Rc<Entry>) -> Rc<SongNode> {
        SongNode::detached(self.ctx, Some(entry))
    }

    /// `new LuaSongNode(node, parent, recursive, settings)`.
    fn wrap(
        &self,
        entry: Option<Rc<Entry>>,
        parent: Option<&Rc<SongNode>>,
        recursive: bool,
    ) -> Rc<SongNode> {
        let node = Rc::new(SongNode {
            entry,
            parent: parent.map(Rc::downgrade),
            children: RefCell::new(Vec::new()),
            opened: Cell::new(false),
            virtual_box: Cell::new(false),
            ctx: self.ctx.clone(),
        });
        if recursive {
            self.fetch_children(&node);
        }
        node
    }

    /// `LuaSongNodeRoot`-style generated back or random entry under `parent`.
    fn generated(&self, kind: Kind, parent: &Rc<SongNode>) -> Rc<SongNode> {
        self.wrap(Some(Rc::new(Entry::generated(kind))), Some(parent), false)
    }

    /// `LuaSongList.BuildVirtualFolder` (LuaSongList.cs:404-426): a box with a back box at its start, one every
    /// `SubBackBoxFrequency` songs, and a random box at its end; the songs are re-wrapped under it.
    pub(super) fn virtual_folder(
        &self,
        parent: Option<&Rc<SongNode>>,
        songs: &[Rc<SongNode>],
        title: String,
        genre: String,
    ) -> Rc<SongNode> {
        let mut entry = Entry::generated(Kind::Box);
        entry.title = title;
        entry.genre = genre;
        let folder = self.wrap(Some(Rc::new(entry)), parent, false);
        folder.virtual_box.set(true);
        let frequency = i64::from(self.opts.sub_back_box_frequency);
        let mut children = vec![self.generated(Kind::BackBox, &folder)];
        for (count, song) in songs.iter().enumerate() {
            children.push(self.wrap(song.entry.clone(), Some(&folder), false));
            if frequency > 0 && (count as i64 + 1) % frequency == 0 {
                children.push(self.generated(Kind::BackBox, &folder));
            }
        }
        children.push(self.generated(Kind::Random, &folder));
        *folder.children.borrow_mut() = children;
        folder
    }

    /// `LuaSongNode._FetchChildren`.
    fn fetch_children(&self, node: &Rc<SongNode>) {
        let Some(entry) = node.entry.clone() else {
            return;
        };
        let mut children = Vec::new();
        for child in &entry.children {
            if !excluded_at_generation(child, self.opts) {
                children.push(self.wrap(Some(child.clone()), Some(node), true));
            }
        }
        self.alter_node_list(&mut children, node);
        *node.children.borrow_mut() = children;
    }

    /// `AlterNodeListWithRequestedNodes`: back boxes every `SubBackBoxFrequency + 1` entries, and a
    /// random box at the end.
    fn alter_node_list(&self, children: &mut Vec<Rc<SongNode>>, parent: &Rc<SongNode>) {
        if self.opts.sub_back_box_frequency > 0 {
            let step = self.opts.sub_back_box_frequency as usize + 1;
            let mut index = 0;
            while index <= children.len() {
                children.insert(index, self.generated(Kind::BackBox, parent));
                index += step;
            }
        }
        if self.opts.append_sub_random_boxes {
            children.push(self.generated(Kind::Random, parent));
        }
    }

    pub(super) fn call_pred(
        &self,
        predicate: &Function,
        node: Rc<SongNode>,
        depth: Option<usize>,
    ) -> bool {
        let arg = match node_value(self.lua, Some(node)) {
            Ok(value) => value,
            Err(error) => {
                self.ctx.pop_error(format!("song predicate: {error}"));
                return false;
            }
        };
        let result = match depth {
            Some(depth) => predicate.call::<Value>((arg, depth as i64)),
            None => predicate.call::<Value>(arg),
        };
        match result {
            Ok(value) => truthy(&value),
            Err(error) => {
                self.ctx.pop_error(format!("song predicate: {error}"));
                false
            }
        }
    }

    pub(super) fn passes(&self, predicate: Option<&Function>, node: &Rc<SongNode>) -> bool {
        match predicate {
            Some(predicate) => self.call_pred(predicate, node.clone(), None),
            None => true,
        }
    }

    /// `LuaSongList.ReloadSongList`.
    pub(super) fn build(&self, library: &[Rc<Entry>]) -> ListState {
        let root = self.wrap(None, None, false);
        let mut scanning: Vec<Rc<Entry>> = library.to_vec();
        if let Some(node) = &self.opts.root_genre_folder_node {
            if let Some(entry) = node.entry.as_ref().filter(|entry| entry.kind == Kind::Box) {
                scanning = entry.children.clone();
            }
        } else if let Some(name) = &self.opts.root_genre_folder {
            if let Some(found) = find_genre_box(library, name) {
                scanning = found.children.clone();
            }
        }

        let mut top = Vec::new();
        match (
            &self.opts.tree_song_predicate,
            &self.opts.tree_folder_predicate,
        ) {
            (Some(song), folder) => {
                let entries = self.gather_tree(library, song, folder.as_ref());
                self.mount_tree(&entries, &root, &mut top);
            }
            (None, _) => {
                for entry in &scanning {
                    if !excluded_at_generation(entry, self.opts) {
                        top.push(self.wrap(Some(entry.clone()), Some(&root), true));
                    }
                }
            }
        }
        *root.children.borrow_mut() = top;
        if self.opts.append_main_random_box {
            let random = self.generated(Kind::Random, &root);
            root.children.borrow_mut().push(random);
        }

        let mut state = ListState {
            root: root.clone(),
            current: None,
            page: Vec::new(),
            saved: None,
            virtual_folder: None,
        };
        state.current = root.children().first().cloned();
        state.page = current_page(&state.root, state.current.as_ref(), self.opts);
        if !state.page.is_empty()
            && !state
                .current
                .as_ref()
                .is_some_and(|c| contains(&state.page, c))
        {
            state.current = state.page.first().cloned();
        }
        state
    }

    /// `LuaSongList.GatherTree`: every song the predicate accepts, with the folders the folder
    /// predicate names given way.
    fn gather_tree(
        &self,
        library: &[Rc<Entry>],
        song: &Function,
        folder: Option<&Function>,
    ) -> Vec<TreeEntry> {
        let mut gather = Gather {
            builder: self,
            song,
            folder,
            accepted: HashMap::new(),
            opened: HashMap::new(),
            holds: HashMap::new(),
            kept: HashMap::new(),
            kept_in_opened: HashSet::new(),
        };
        gather.keep(library, false, 0);
        let mut entries = Vec::new();
        gather.gather(library, &mut entries, 0);
        entries
    }

    /// `LuaSongList.MountTree`.
    fn mount_tree(
        &self,
        entries: &[TreeEntry],
        parent: &Rc<SongNode>,
        into: &mut Vec<Rc<SongNode>>,
    ) {
        for tree_entry in entries {
            let node = self.wrap(Some(tree_entry.entry.clone()), Some(parent), false);
            if tree_entry.entry.kind == Kind::Box {
                let mut children = Vec::new();
                self.mount_tree(&tree_entry.children, &node, &mut children);
                self.alter_node_list(&mut children, &node);
                *node.children.borrow_mut() = children;
            }
            into.push(node);
        }
    }
}

pub(super) fn find_genre_box(list: &[Rc<Entry>], name: &str) -> Option<Rc<Entry>> {
    for entry in list {
        if entry.kind == Kind::Box && entry.genre == name {
            return Some(entry.clone());
        }
        if let Some(found) = find_genre_box(&entry.children, name) {
            return Some(found);
        }
    }
    None
}

/// `LuaSongList.Gather` state: the predicate caches and the song each duplicate keeps.
pub(super) struct Gather<'g, 'a> {
    pub(super) builder: &'g Builder<'a>,
    pub(super) song: &'g Function,
    pub(super) folder: Option<&'g Function>,
    pub(super) accepted: HashMap<usize, bool>,
    pub(super) opened: HashMap<usize, bool>,
    pub(super) holds: HashMap<usize, bool>,
    pub(super) kept: HashMap<String, Rc<Entry>>,
    pub(super) kept_in_opened: HashSet<String>,
}

impl Gather<'_, '_> {
    fn key(entry: &Rc<Entry>) -> usize {
        Rc::as_ptr(entry) as usize
    }

    fn is_song(&mut self, entry: &Rc<Entry>) -> bool {
        if entry.kind != Kind::Score || excluded_at_generation(entry, self.builder.opts) {
            return false;
        }
        let key = Self::key(entry);
        if let Some(&result) = self.accepted.get(&key) {
            return result;
        }
        let node = self.builder.detached(entry.clone());
        let result = self.builder.call_pred(self.song, node, None);
        self.accepted.insert(key, result);
        result
    }

    fn opens(&mut self, entry: &Rc<Entry>, depth: usize) -> bool {
        let Some(folder) = self.folder else {
            return false;
        };
        let key = Self::key(entry);
        if let Some(&result) = self.opened.get(&key) {
            return result;
        }
        let node = self.builder.detached(entry.clone());
        let result = self.builder.call_pred(folder, node, Some(depth));
        self.opened.insert(key, result);
        result
    }

    fn shown(&mut self, entry: &Rc<Entry>) -> bool {
        if !self.is_song(entry) {
            return false;
        }
        let id = entry.unique_id();
        if id.is_empty() {
            return true;
        }
        match self.kept.get(id) {
            None => true,
            Some(copy) => Rc::ptr_eq(copy, entry),
        }
    }

    fn holds(&mut self, entry: &Rc<Entry>) -> bool {
        if entry.kind != Kind::Box || excluded_at_generation(entry, self.builder.opts) {
            return false;
        }
        let key = Self::key(entry);
        if let Some(&result) = self.holds.get(&key) {
            return result;
        }
        let mut result = false;
        for child in &entry.children {
            if self.shown(child) || self.holds(child) {
                result = true;
                break;
            }
        }
        self.holds.insert(key, result);
        result
    }

    fn keep(&mut self, nodes: &[Rc<Entry>], in_opened: bool, depth: usize) {
        for node in nodes {
            if excluded_at_generation(node, self.builder.opts) {
                continue;
            }
            if node.kind == Kind::Box {
                let inside = in_opened || self.opens(node, depth);
                self.keep(&node.children, inside, depth + 1);
            } else if self.is_song(node) {
                let id = node.unique_id().to_string();
                if id.is_empty() {
                    continue;
                }
                let known = self.kept.contains_key(&id);
                if !known || (in_opened && !self.kept_in_opened.contains(&id)) {
                    self.kept.insert(id.clone(), node.clone());
                    if in_opened {
                        self.kept_in_opened.insert(id);
                    }
                }
            }
        }
    }

    fn gather(&mut self, nodes: &[Rc<Entry>], into: &mut Vec<TreeEntry>, depth: usize) {
        for node in nodes {
            if excluded_at_generation(node, self.builder.opts) {
                continue;
            }
            match node.kind {
                Kind::Score => {
                    if self.shown(node) {
                        into.push(TreeEntry {
                            entry: node.clone(),
                            children: Vec::new(),
                        });
                    }
                }
                Kind::Box => {
                    // A folder gives way (its songs are listed directly) when it is opened, or when
                    // it holds no shown song of its own and at most one folder that holds songs.
                    let gives_way = if self.opens(node, depth) {
                        true
                    } else {
                        let mut any_shown = false;
                        for child in &node.children {
                            if self.shown(child) {
                                any_shown = true;
                                break;
                            }
                        }
                        if any_shown {
                            false
                        } else {
                            let mut holding = 0;
                            for child in &node.children {
                                if self.holds(child) {
                                    holding += 1;
                                }
                            }
                            holding < 2
                        }
                    };
                    if gives_way {
                        self.gather(&node.children, into, depth + 1);
                    } else {
                        let mut folder = TreeEntry {
                            entry: node.clone(),
                            children: Vec::new(),
                        };
                        self.gather(&node.children, &mut folder.children, depth + 1);
                        into.push(folder);
                    }
                }
                Kind::BackBox | Kind::Random => {}
            }
        }
    }
}

// ---- list cursor and paging (LuaSongList navigation) -------------------------------------------

pub(super) struct ListState {
    pub(super) root: Rc<SongNode>,
    pub(super) current: Option<Rc<SongNode>>,
    pub(super) page: Vec<Rc<SongNode>>,
    /// The cursor before `OpenVirtualFolder` entered a virtual folder (`_preVirtualFolderNode`, cs:483).
    pub(super) saved: Option<Rc<SongNode>>,
    /// The virtual folder that `OpenVirtualFolder` opened: held here while it is open, since the nodes under it
    /// reach their folder only through a weak link (C# keeps it through the cursor).
    pub(super) virtual_folder: Option<Rc<SongNode>>,
}

impl ListState {
    pub(super) fn empty(ctx: &Ctx) -> ListState {
        ListState {
            root: SongNode::detached(ctx, None),
            current: None,
            page: Vec::new(),
            saved: None,
            virtual_folder: None,
        }
    }
}

pub(super) fn contains(page: &[Rc<SongNode>], node: &Rc<SongNode>) -> bool {
    page.iter().any(|item| Rc::ptr_eq(item, node))
}

pub(super) fn leaves(node: &Rc<SongNode>, out: &mut Vec<Rc<SongNode>>) {
    if node.is_leaf() {
        out.push(node.clone());
    } else {
        for child in node.children() {
            leaves(&child, out);
        }
    }
}

/// `LuaSongList.GetCurrentPage`.
pub(super) fn current_page(
    root: &Rc<SongNode>,
    current: Option<&Rc<SongNode>>,
    opts: &ListOptions,
) -> Vec<Rc<SongNode>> {
    let mut page = if opts.flatten_opened_folders {
        let mut out = Vec::new();
        leaves(root, &mut out);
        out
    } else {
        current.map_or_else(Vec::new, SongNode::siblings)
    };
    page.retain(|node| !excluded_at_execution(node, opts));
    page
}

pub(super) fn index_in_page(page: &[Rc<SongNode>], node: Option<&Rc<SongNode>>) -> Option<usize> {
    let node = node?;
    page.iter().position(|item| Rc::ptr_eq(item, node))
}

/// `LuaSongList.GetSongNodeAtOffset`.
pub(super) fn node_at_offset(
    state: &ListState,
    opts: &ListOptions,
    offset: i64,
) -> Option<Rc<SongNode>> {
    let current = index_in_page(&state.page, state.current.as_ref())? as i64;
    let index = current + offset;
    let count = state.page.len() as i64;
    if opts.modulo_pagination {
        let wrapped = ((index % count) + count) % count;
        Some(state.page[wrapped as usize].clone())
    } else if (0..count).contains(&index) {
        Some(state.page[index as usize].clone())
    } else {
        None
    }
}

/// `LuaSongList.Move`.
pub(super) fn move_cursor(state: &mut ListState, opts: &ListOptions, offset: i64) {
    let Some(current) = index_in_page(&state.page, state.current.as_ref()) else {
        return;
    };
    let count = state.page.len() as i64;
    let index = current as i64 + offset;
    let target = if opts.modulo_movement {
        ((index % count) + count) % count
    } else {
        index.clamp(0, count - 1)
    };
    state.current = Some(state.page[target as usize].clone());
}

/// `LuaSongList.OpenFolder`.
pub(super) fn open_folder(state: &mut ListState, opts: &ListOptions) -> bool {
    let Some(current) = state.current.clone() else {
        return false;
    };
    if !(current.is_folder() && !current.opened.get() && current.child_count() > 0) {
        return false;
    }
    current.opened.set(true);
    state.current = current.child_at(0);
    state.page = current_page(&state.root, state.current.as_ref(), opts);
    true
}

/// `LuaSongList.CloseFolder`.
pub(super) fn close_folder(state: &mut ListState, opts: &ListOptions) -> bool {
    let Some(current) = state.current.clone() else {
        return false;
    };
    if current.is_root() {
        return false;
    }
    let Some(parent) = current.parent() else {
        return false;
    };
    if !(parent.is_folder() && parent.opened.get()) {
        return false;
    }
    state.current = Some(parent.clone());
    parent.opened.set(false);
    state.page = current_page(&state.root, state.current.as_ref(), opts);
    // a virtual folder is not on the real page: the cursor goes back to where OpenVirtualFolder found it, when that is
    // on the page, else to the page's first node (cs:366-373)
    if index_in_page(&state.page, state.current.as_ref()).is_none() {
        let saved = state.saved.take();
        state.virtual_folder = None;
        state.current = match saved {
            Some(saved) if index_in_page(&state.page, Some(&saved)).is_some() => Some(saved),
            _ => state.page.first().cloned(),
        };
    }
    true
}

/// A node argument that may be nil (`None`), as `OpenVirtualFolder`'s base folder is.
pub(super) fn optional_node(value: &Value) -> Result<Option<Rc<SongNode>>> {
    match value {
        Value::Nil => Ok(None),
        other => node_arg(other).map(Some),
    }
}

/// `LuaSongList.SongsFromTable` (cs:387-400): the nodes of a Lua array, from index 1 up to the first nil.
pub(super) fn songs_from_table(table: &Table) -> Result<Vec<Rc<SongNode>>> {
    let mut songs = Vec::new();
    for value in table.clone().sequence_values::<Value>() {
        if let Ok(node) = node_arg(&value?) {
            songs.push(node);
        }
    }
    Ok(songs)
}

pub(super) fn find_first(
    node: &Rc<SongNode>,
    matches: &dyn Fn(&Rc<SongNode>) -> bool,
    only_songs: bool,
) -> Option<Rc<SongNode>> {
    if matches(node) && (!only_songs || node.is_song()) {
        return Some(node.clone());
    }
    node.children()
        .iter()
        .find_map(|child| find_first(child, matches, only_songs))
}

pub(super) fn find_all(
    node: &Rc<SongNode>,
    matches: &dyn Fn(&Rc<SongNode>) -> bool,
    only_songs: bool,
    out: &mut Vec<Rc<SongNode>>,
) {
    if matches(node) && (!only_songs || node.is_song()) {
        out.push(node.clone());
    }
    for child in node.children() {
        find_all(&child, matches, only_songs, out);
    }
}

thread_local! {
    static RNG: Cell<u64> = Cell::new(
        SystemTime::now().duration_since(UNIX_EPOCH).map_or(0x9E37_79B9_7F4A_7C15, |d| d.as_nanos() as u64) | 1,
    );
}

/// A uniform index below `len` (xorshift64; `len` must be non-zero).
pub(super) fn random_index(len: usize) -> usize {
    RNG.with(|state| {
        let mut x = state.get();
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        state.set(x);
        (x % len as u64) as usize
    })
}
