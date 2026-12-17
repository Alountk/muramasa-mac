//! What the launcher knows and what its buttons do, apart from how it is drawn.
use crate::prefs::{Env, Prefs, Setting};
use gamedir::{
    addcont, inspect, remember, remember_addcont, remembered_addcont, remembered_folder, report,
    Found,
};
use std::path::{Path, PathBuf};

/// The pages of the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Game,
    Controls,
    Display,
    Audio,
    Graphics,
    Update,
    SaveFolder,
}

impl Tab {
    pub const ALL: [Tab; 7] = [
        Tab::Game,
        Tab::Controls,
        Tab::Display,
        Tab::Audio,
        Tab::Graphics,
        Tab::Update,
        Tab::SaveFolder,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Tab::Game => "Game",
            Tab::Controls => "Controls",
            Tab::Display => "Display",
            Tab::Audio => "Audio",
            Tab::Graphics => "Graphics",
            Tab::Update => "Update",
            Tab::SaveFolder => "Save Folder",
        }
    }
}

/// What an action of the Controls page waits for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Waiting {
    /// An index of `ACTIONS`.
    pub action: usize,
    /// A controller's button; else a key.
    pub pad: bool,
}

/// What the check of a folder said.
#[derive(Debug, PartialEq, Eq)]
pub struct Check {
    pub ready: bool,
    pub says: String,
}

/// What runs in the background while the page waits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Work {
    Decrypting,
    Moving,
    Translating,
    Textures,
    Updating,
}

/// What the launcher knows of newer versions of the application.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum News {
    /// Nobody has asked yet.
    Unknown,
    Checking,
    /// The version running is the newest.
    Latest,
    Newer(provision::update::Release),
    Failed(String),
}

/// A piece of work for a thread: everything it needs, so that it touches no state of the launcher.
#[derive(Debug, PartialEq, Eq)]
pub enum Job {
    Decrypt {
        tool: PathBuf,
        folder: PathBuf,
        out: PathBuf,
    },
    Move {
        folder: PathBuf,
        inside: PathBuf,
        /// Where the add-on folder chosen by hand is inside the game, when it is: it moves with the game, and the file
        /// that keeps the choice is `settings`.
        addcont: Option<PathBuf>,
        settings: PathBuf,
    },
    Translate {
        patch: PathBuf,
        source: PathBuf,
        destination: PathBuf,
        game: PathBuf,
    },
    /// Downloads the release and puts it in place of the application at `app`.
    Install {
        app: PathBuf,
        release: provision::update::Release,
    },
    /// Takes the unpacked textures of the packs that are not chosen away (a pack's file keeps them) and unpacks the
    /// chosen one, `(pack file, folder)`, when its folder is not there.
    Textures {
        unpack: Option<(PathBuf, PathBuf)>,
        /// Each folder with the pack file that unpacks it again.
        remove: Vec<(PathBuf, PathBuf)>,
        /// A pack just added, `(where it waits, where it is kept)`: it is kept once it has unpacked.
        adopt: Option<(PathBuf, PathBuf)>,
        says: String,
    },
}

/// What a job came to: the folder the game is in now with a word for the player, or why it failed.
#[derive(Debug, PartialEq, Eq)]
pub struct Done {
    pub work: Work,
    pub result: Result<(PathBuf, Option<String>), String>,
}

pub struct Launcher {
    /// Milliseconds since the window opened: the clock the marquees of long names run by.
    pub clock: u64,
    /// Set by drawing when some text was too long for its place and is moving, so the window keeps redrawing.
    pub scrolling: std::cell::Cell<bool>,
    pub tab: Tab,
    pub folder: Option<PathBuf>,
    pub check: Option<Check>,
    /// The add-on content the player will give the game: the folder chosen by hand, else the one found in the game's.
    pub addcont: Option<PathBuf>,
    /// What `MURAMASA_ADDCONT` names, which the player gives the game before any other folder.
    addcont_named: Option<PathBuf>,
    /// Something to tell the player of the launcher after an action, such as why the game could not start.
    pub notice: Option<String>,
    /// Something to tell that is not a problem: what was done, or what is being done.
    pub status: Option<String>,
    /// What runs in the background, if anything: nothing else is started meanwhile.
    pub working: Option<Work>,
    /// The window was asked to close while work ran: it closes when the work is done.
    closing: bool,
    /// Whether the folder is the game as it comes off the console, which a tool can decrypt.
    console: bool,
    /// The update file of the game, which the translation's patch is applied to, when the folder is the game.
    update: Option<PathBuf>,
    /// What `MURAMASA_DECRYPT` names: the tool that decrypts the console's folders.
    decrypt_named: Option<String>,
    /// Where the game goes when it is moved into the application, when the program is one.
    inside: Option<PathBuf>,
    /// While the game runs the window is hidden and Play does nothing.
    pub playing: bool,
    /// Whether the game is the one inside the application: the player runs that one before any folder kept.
    bundle: Option<PathBuf>,
    settings_file: PathBuf,
    /// The settings the Display and Audio pages edit.
    pub prefs: Prefs,
    /// The action of the Controls page that waits for the key or the controller button it is to have.
    pub rebinding: Option<Waiting>,
    /// The controller connected, whose button names the Controls page shows; none when there is not one.
    pub controller: Option<settings::Controller>,
    /// The action of the Controls page the pointer last was on: its buttons are the ones lit on the controller.
    pub focus: Option<usize>,
    /// Where the player keeps the game's saves.
    savedata: Option<PathBuf>,
    /// The names of the screens connected, as the window last saw them.
    pub monitors: Vec<String>,
    /// The names of the sound outputs, as the Audio page last listed them.
    pub outputs: Vec<String>,
    /// The names of the texture packs, as the Graphics page last listed them.
    pub packs: Vec<String>,
    /// What is known of newer versions.
    pub news: News,
    /// The version running.
    pub version: String,
    /// The application the launcher runs from, when it is a `.app`: the one an update replaces.
    app: Option<PathBuf>,
    /// Set when an update was installed: the application to open again before this one ends.
    pub relaunch: Option<PathBuf>,
    /// Whether RecompLauncher started the program: it installs and updates the application, so this one never looks
    /// for a newer version and never replaces itself.
    pub managed: bool,
}

impl Launcher {
    /// The launcher as it opens: the folder of the last run, checked again.
    /// `bundled` is the game inside the application, when there is one that can run: the player prefers it to any
    /// folder, so it is the game shown and no other can be chosen.
    pub fn open(settings_file: PathBuf, bundled: Option<PathBuf>) -> Launcher {
        let mut launcher = Launcher {
            clock: 0,
            scrolling: std::cell::Cell::new(false),
            tab: Tab::Game,
            folder: None,
            check: None,
            addcont: None,
            addcont_named: None,
            notice: None,
            status: None,
            working: None,
            closing: false,
            console: false,
            update: None,
            decrypt_named: None,
            inside: None,
            playing: false,
            bundle: bundled.clone(),
            prefs: Prefs::load(settings_file.clone()),
            rebinding: None,
            controller: None,
            focus: None,
            savedata: None,
            monitors: Vec::new(),
            outputs: Vec::new(),
            packs: Vec::new(),
            news: News::Unknown,
            version: env!("CARGO_PKG_VERSION").to_string(),
            app: std::env::current_exe()
                .ok()
                .and_then(|exe| provision::update::bundle_of(&exe)),
            relaunch: None,
            managed: false,
            settings_file,
        };
        if let Some(folder) = bundled.or_else(|| remembered_folder(&launcher.settings_file)) {
            launcher.choose(folder);
        }
        launcher
    }

    /// Takes `folder` as the game and checks it.
    pub fn choose(&mut self, folder: PathBuf) {
        // A move is about to delete the folder, and a decryption is about to write another: nothing is chosen meanwhile.
        if self.working.is_some() {
            return;
        }
        // The player runs the game inside the app whenever it can, so no other folder is taken while that holds.
        if let Some(bundle) = self.bundle.clone() {
            if folder != bundle && matches!(inspect(&bundle), Found::Ready(_)) {
                self.notice =
                    Some("The game is inside the app, and that is the one that runs".to_string());
                return;
            }
        }
        let (ready, says) = report(&folder);
        (self.console, self.update) = match inspect(&folder) {
            Found::Ready(game) => (
                false,
                game.app0
                    .first()
                    .map(|update| update.join("NinPriPatch.cpk")),
            ),
            found => (found == Found::Console, None),
        };
        self.check = Some(Check { ready, says });
        self.folder = Some(folder);
        self.notice = None;
        self.status = None;
        self.refresh_addcont();
    }

    fn refresh_addcont(&mut self) {
        let game = match self.folder.as_deref().map(inspect) {
            Some(Found::Ready(game)) => Some(game),
            _ => None,
        };
        self.addcont = self
            .addcont_named
            .clone()
            .or_else(|| addcont(&self.settings_file, game.as_ref()));
    }

    /// The add-on folder the environment names, which the player prefers to any other.
    pub fn name_addcont(&mut self, folder: Option<PathBuf>) {
        self.addcont_named = folder;
        self.refresh_addcont();
    }

    /// Takes `folder` as the add-on content, which the player finds again in the file kept beside the settings.
    pub fn choose_addcont(&mut self, folder: PathBuf) {
        if !folder.join("OBOROMURAMASAPK1").is_dir() {
            self.notice =
                Some("That is not the DLC folder: OBOROMURAMASAPK1 is not in it".to_string());
            return;
        }
        match remember_addcont(&self.settings_file, &folder) {
            Ok(()) if self.addcont_named.is_some() => {
                self.notice = Some(
                    "MURAMASA_ADDCONT is set, so the game gets that folder instead".to_string(),
                );
            }
            Ok(()) => self.notice = None,
            Err(e) => self.notice = Some(format!("Could not keep the DLC folder: {e}")),
        }
        self.refresh_addcont();
    }

    /// Whether Play can start the game: the folder is there, checked, and it is the game.
    pub fn can_play(&self) -> bool {
        !self.playing && self.working.is_none() && self.check.as_ref().is_some_and(|c| c.ready)
    }

    /// Keeps the folder for the player, which finds the game there. The folder to run, or why not.
    pub fn prepare_to_play(&mut self) -> Result<PathBuf, String> {
        // A game inside the app that works again is the one the player will run, whatever was chosen meanwhile.
        if let Some(bundle) = self.bundle.clone() {
            if matches!(inspect(&bundle), Found::Ready(_)) {
                self.choose(bundle);
            }
        }
        if !self.can_play() {
            return Err("There is no game to play yet".to_string());
        }
        let folder = self.folder.clone().expect("a ready game has a folder");
        // The folder may have changed since it was chosen: look again before keeping it.
        self.choose(folder.clone());
        if !self.can_play() {
            return Err(self
                .check
                .as_ref()
                .map_or_else(String::new, |c| c.says.clone()));
        }
        remember(&self.settings_file, &folder)
            .map_err(|e| format!("Could not keep the game folder: {e}"))?;
        Ok(folder)
    }

    /// Changes one setting of the Display, Audio or Graphics page a step and saves it; a failure to save is the notice.
    /// A texture pack chosen has to be unpacked: that is the job to start.
    pub fn adjust(&mut self, what: Setting, up: bool) -> Option<Job> {
        // A pack is being unpacked: the choice waits until it is done.
        if what == Setting::TexturePack && self.working.is_some() {
            return None;
        }
        let env = Env {
            spanish: self.spanish(),
            monitors: &self.monitors,
            outputs: &self.outputs,
            packs: &self.packs,
        };
        if !self.prefs.adjust(what, up, &env) {
            return None;
        }
        self.notice = self.prefs.failed.clone();
        (what == Setting::TexturePack)
            .then(|| self.textures_job(None))
            .flatten()
    }

    /// Whether the launcher looks for a newer version when it opens.
    pub fn check_at_start(&self) -> bool {
        !self.managed && self.prefs.settings.check_updates
    }

    /// Starts a look for a newer version; false when one is already under way.
    pub fn begin_check(&mut self) -> bool {
        if self.managed || self.news == News::Checking {
            return false;
        }
        self.news = News::Checking;
        true
    }

    /// Takes what GitHub said of the newest release.
    pub fn checked(&mut self, newest: Result<provision::update::Release, String>) {
        self.news = match newest {
            Ok(release) if provision::update::is_newer(&self.version, &release.version) => {
                News::Newer(release)
            }
            Ok(_) => News::Latest,
            Err(why) => News::Failed(why),
        };
    }

    /// The newer release there is, when there is one.
    pub fn newer(&self) -> Option<&provision::update::Release> {
        match &self.news {
            News::Newer(release) => Some(release),
            _ => None,
        }
    }

    /// The application the launcher runs from, when it is one that an update can replace.
    pub fn app_path(&self) -> Option<&Path> {
        self.app.as_deref()
    }

    #[cfg(test)]
    pub fn set_app_for_test(&mut self, app: Option<PathBuf>) {
        self.app = app;
    }

    /// Whether the newer release can be installed here: the program runs from a `.app` and nothing else is going on.
    pub fn can_install(&self) -> bool {
        !self.managed
            && self.newer().is_some()
            && self.app.is_some()
            && self.working.is_none()
            && !self.playing
    }

    /// The work of installing the newer release: it replaces the application, the game inside it goes along.
    pub fn install_job(&mut self) -> Option<Job> {
        if !self.can_install() {
            return None;
        }
        let release = self.newer()?.clone();
        let app = self.app.clone()?;
        self.begin(Work::Updating, "Downloading the update…");
        Some(Job::Install { app, release })
    }

    /// Lists the texture packs there are now.
    pub fn refresh_packs(&mut self) {
        self.packs = provision::texpack::list(&provision::texpack::folder(&self.settings_file));
    }

    /// Adds the texture pack `file` (a `.muratex`) to the packs folder, chooses it and starts unpacking it. A pack of
    /// the same name is replaced, and its old unpacked folder goes with it. Nothing changes when `file` is not a pack.
    pub fn add_pack(&mut self, file: &Path) -> Option<Job> {
        if self.working.is_some() {
            return None;
        }
        let ext = provision::texpack::EXTENSION;
        let name = file
            .file_stem()
            .and_then(|n| n.to_str())
            .filter(|n| settings::is_pack_name(n) && file.extension().is_some_and(|e| e == ext));
        let Some(name) = name else {
            self.notice = Some(format!(
                "That is not a texture pack: it needs a .{ext} file."
            ));
            return None;
        };
        let packs = provision::texpack::folder(&self.settings_file);
        let target = packs.join(format!("{name}.{ext}"));
        let staged = packs.join(format!("{name}.{ext}.new"));
        // The copy waits under another name: a pack that does not unpack must not replace one that does.
        let copied = std::fs::create_dir_all(&packs).and_then(|()| {
            std::fs::copy(file, &staged)?;
            Ok(())
        });
        if let Err(e) = copied {
            let _ = std::fs::remove_file(&staged);
            self.notice = Some(format!("The texture pack was not added: {e}"));
            return None;
        }
        let name = name.to_string();
        self.prefs.set_texture_pack(Some(name.clone()));
        let folder = settings::texture_pack_dir(&self.settings_file, &name);
        self.textures_job(Some((staged.clone(), folder, (staged, target))))
    }

    /// The work the pack now chosen needs: its folder unpacked when it is not, and the other packs' folders taken away
    /// (only those a pack file keeps, so nothing is lost that cannot be unpacked again). None when there is none.
    fn textures_job(
        &mut self,
        added: Option<(PathBuf, PathBuf, (PathBuf, PathBuf))>,
    ) -> Option<Job> {
        let chosen = self.prefs.settings.texture_pack.clone();
        let file = |name: &str| {
            provision::texpack::folder(&self.settings_file)
                .join(format!("{name}.{}", provision::texpack::EXTENSION))
        };
        let folder = |name: &str| settings::texture_pack_dir(&self.settings_file, name);
        let remove: Vec<(PathBuf, PathBuf)> = self
            .packs
            .iter()
            .filter(|name| Some(*name) != chosen.as_ref())
            .filter(|name| file(name).is_file())
            .filter_map(|name| Some((folder(name).parent()?.to_path_buf(), file(name))))
            .filter(|(dir, _)| dir.exists())
            .collect();
        let (unpack, adopt) = match added {
            Some((staged, folder, adopt)) => (Some((staged, folder)), Some(adopt)),
            None => (
                chosen
                    .as_ref()
                    .filter(|name| !folder(name).is_dir())
                    .map(|name| (file(name), folder(name))),
                None,
            ),
        };
        if unpack.is_none() && remove.is_empty() {
            return None;
        }
        let says = match &chosen {
            Some(name) => format!("Textures ready: {name}. They apply when the game starts."),
            None => "Textures off: the game uses its own pictures.".to_string(),
        };
        self.begin(Work::Textures, "Unpacking the textures…");
        Some(Job::Textures {
            unpack,
            remove,
            adopt,
            says,
        })
    }

    /// The action `action` of the Controls page waits for the next key (`pad` false) or controller button; choosing the
    /// one that waits again cancels. With no controller connected there is no button to wait for.
    pub fn rebind(&mut self, action: usize, pad: bool) {
        let wanted = Waiting { action, pad };
        if self.rebinding == Some(wanted) {
            self.rebinding = None;
        } else if pad && self.controller.is_none() {
            self.rebinding = None;
            self.notice = Some("No controller is connected.".to_string());
        } else {
            self.rebinding = Some(wanted);
        }
    }

    /// The window lost focus: a controller button pressed meanwhile (in another application) must not be taken as the
    /// one an action waits for, so a wait for a button ends. A wait for a key needs the focus anyway.
    pub fn lose_focus(&mut self) {
        if self.rebinding.is_some_and(|w| w.pad) {
            self.rebinding = None;
        }
    }

    /// A key was pressed while an action waits: Escape cancels; for an action that waits for a key, a key that
    /// cannot be mapped is asked again for and any other is the action's.
    pub fn capture_key(&mut self, key: winit::keyboard::KeyCode) {
        let Some(waiting) = self.rebinding else {
            return;
        };
        if key == winit::keyboard::KeyCode::Escape {
            self.rebinding = None;
        } else if waiting.pad {
            // It waits for a controller's button: a key is not one.
        } else if self.prefs.bind_key(waiting.action, key) {
            self.rebinding = None;
            self.notice = self.prefs.failed.clone();
        } else {
            self.notice =
                Some("That key cannot be used. Press another, or Esc to cancel.".to_string());
        }
    }

    /// A controller's button was pressed while an action waits for one: it is the action's, unless it cannot be.
    pub fn capture_pad(&mut self, button: gilrs::Button) {
        let Some(waiting) = self.rebinding.filter(|w| w.pad) else {
            return;
        };
        if self.prefs.bind_pad(waiting.action, button) {
            self.rebinding = None;
            self.notice = self.prefs.failed.clone();
        } else {
            self.notice = Some(
                "That button cannot be used here. Press another, or Esc to cancel.".to_string(),
            );
        }
    }

    /// The action the Controls page shows lit: the one waiting for a key or a button, else the one the pointer last
    /// was on.
    pub fn in_view(&self) -> Option<usize> {
        self.rebinding.map(|w| w.action).or(self.focus)
    }

    /// The pointer is on the boxes of `action` (none: it is not on any, and the last one stays in view). True when
    /// that changes what is shown.
    pub fn look_at(&mut self, action: Option<usize>) -> bool {
        let Some(action) = action else {
            return false;
        };
        self.focus.replace(action) != Some(action)
    }

    /// The keys and buttons back to the defaults.
    pub fn restore_controls(&mut self) {
        self.rebinding = None;
        self.prefs.restore_controls();
        self.notice = self.prefs.failed.clone();
    }

    /// Where the saves are, as the player finds them.
    pub fn use_savedata(&mut self, folder: Option<PathBuf>) {
        self.savedata = folder;
    }

    pub fn savedata(&self) -> Option<&Path> {
        self.savedata.as_deref()
    }

    /// What the save folder holds, in a line: nothing yet, or how many files the game has saved.
    pub fn saves_say(&self) -> String {
        let Some(folder) = &self.savedata else {
            return "The save folder is not known: there is no home folder.".to_string();
        };
        // A folder not made yet is empty; one that cannot be read is said so, not shown as empty.
        let saved = match std::fs::read_dir(folder.join("files")) {
            Ok(entries) => {
                let mut count = 0;
                for entry in entries {
                    if let Err(e) = entry {
                        return format!("The saves could not be read: {e}");
                    }
                    count += 1;
                }
                count
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => 0,
            Err(e) => return format!("The saves could not be read: {e}"),
        };
        match saved {
            0 => "Nothing saved yet.".to_string(),
            1 => "1 saved file.".to_string(),
            n => format!("{n} saved files."),
        }
    }

    /// The save folder, made if the game has not made it yet, so that it can be opened.
    pub fn savedata_to_open(&mut self) -> Option<PathBuf> {
        let folder = self.savedata.clone()?;
        match std::fs::create_dir_all(&folder) {
            Ok(()) => Some(folder),
            Err(e) => {
                self.notice = Some(format!("Could not make {}: {e}", folder.display()));
                None
            }
        }
    }

    pub fn settings_file(&self) -> &Path {
        &self.settings_file
    }

    /// The tool the environment names for decrypting, which wins over the one in `decrypt.txt`.
    pub fn name_decrypt(&mut self, tool: Option<String>) {
        self.decrypt_named = tool;
    }

    /// Where the game goes when it is moved into the application, when the program is one.
    pub fn use_bundle_folder(&mut self, inside: Option<PathBuf>) {
        self.inside = inside;
    }

    /// The tool that decrypts the console's folders, when one is configured.
    pub fn decrypt_tool(&self) -> Option<PathBuf> {
        provision::decrypt::configured(self.decrypt_named.clone(), self.settings_file.parent())
    }

    /// Whether the Spanish translation is installed: it is shared by every game, so it is looked at each time.
    pub fn spanish(&self) -> bool {
        provision::translation::folder(&self.settings_file)
            .join("NinPriPatch.cpk")
            .is_file()
    }

    /// Whether nothing runs and the game is not playing: the buttons that start work are there only then.
    fn idle(&self) -> bool {
        self.working.is_none() && !self.playing
    }

    /// The folder is the console's, nothing runs, and there is no tool to decrypt it with.
    pub fn missing_tool(&self) -> bool {
        self.idle() && self.console && self.decrypt_tool().is_none()
    }

    /// The window was asked to close. True when it may; while work runs it may not, since closing would leave a partial
    /// copy behind, and it closes when the work is done (`closing`).
    pub fn may_close(&mut self) -> bool {
        if self.working.is_none() {
            return true;
        }
        self.closing = true;
        self.notice = None;
        self.status = Some("The window closes when this is done.".to_string());
        false
    }

    /// The window was asked to close while work ran, and the work is done now.
    pub fn closing(&self) -> bool {
        self.closing && self.working.is_none()
    }

    pub fn can_decrypt(&self) -> bool {
        self.idle() && self.console && self.decrypt_tool().is_some()
    }

    pub fn can_move(&self) -> bool {
        self.idle() && self.can_play_folder() && self.inside.is_some() && self.folder != self.inside
    }

    pub fn can_translate(&self) -> bool {
        self.idle() && self.update.is_some() && !self.spanish()
    }

    /// The folder is there, checked, and it is the game, whatever is running.
    fn can_play_folder(&self) -> bool {
        self.check.as_ref().is_some_and(|c| c.ready)
    }

    /// Begins decrypting the console's folder with the configured tool.
    pub fn decrypt_job(&mut self) -> Option<Job> {
        if !self.can_decrypt() {
            return None;
        }
        let (tool, folder) = (self.decrypt_tool()?, self.folder.clone()?);
        let out = self.settings_file.with_file_name("game");
        self.begin(Work::Decrypting, "Decrypting: this can take a few minutes.");
        Some(Job::Decrypt { tool, folder, out })
    }

    /// Begins moving the game into the application.
    pub fn move_job(&mut self) -> Option<Job> {
        if !self.can_move() {
            return None;
        }
        let (folder, inside) = (self.folder.clone()?, self.inside.clone()?);
        // The player gives the game the folder the environment names before any other, and that variable cannot be
        // changed from here: a folder inside the game would be gone after the move.
        if self
            .addcont_named
            .as_deref()
            .is_some_and(|named| named.starts_with(&folder))
        {
            self.notice = Some(
                "MURAMASA_ADDCONT names a folder inside the game, which the move would delete: change it first"
                    .to_string(),
            );
            return None;
        }
        self.begin(
            Work::Moving,
            "Moving the game into the app: this can take a minute.",
        );
        let addcont = remembered_addcont(&self.settings_file)
            .and_then(|chosen| chosen.strip_prefix(&folder).ok().map(Path::to_path_buf));
        let settings = self.settings_file.clone();
        Some(Job::Move {
            folder,
            inside,
            addcont,
            settings,
        })
    }

    /// Begins installing the translation from the folder of the patch the player downloaded.
    pub fn translate_job(&mut self, patch: PathBuf) -> Option<Job> {
        if !self.can_translate() {
            return None;
        }
        let (source, game) = (self.update.clone()?, self.folder.clone()?);
        let destination = provision::translation::folder(&self.settings_file);
        self.begin(Work::Translating, "Installing the Spanish translation…");
        Some(Job::Translate {
            patch,
            source,
            destination,
            game,
        })
    }

    fn begin(&mut self, work: Work, says: &str) {
        self.working = Some(work);
        self.notice = None;
        self.status = Some(says.to_string());
    }

    /// Takes what a job came to: the game it left, or why it failed.
    pub fn finish(&mut self, done: Done) {
        self.working = None;
        self.status = None;
        // The pack chosen is not there to draw with: the choice goes back to the game's own pictures, even when the
        // window is closing, for what is kept would otherwise name a folder that is not there.
        if done.work == Work::Textures && done.result.is_err() {
            self.prefs.set_texture_pack(None);
        }
        // The window was asked to close meanwhile: there is nothing left to tell.
        if self.closing {
            return;
        }
        match (done.work, done.result) {
            (work, Err(why)) => {
                self.notice = Some(match work {
                    Work::Decrypting => format!("Decrypting failed: {why}"),
                    Work::Moving => format!("Moving failed: {why}"),
                    Work::Translating => format!("The translation was not installed: {why}"),
                    Work::Textures => format!("The textures were not unpacked: {why}"),
                    Work::Updating => format!("The update was not installed: {why}"),
                });
            }
            (Work::Textures, Ok((_, note))) => {
                self.refresh_packs();
                // A choice that could not be saved is not applied when the game starts: that is what to say.
                self.notice = self.prefs.failed.clone();
                self.status = note.filter(|_| self.notice.is_none());
            }
            (Work::Updating, Ok((_, note))) => {
                self.notice = None;
                self.status = note;
                self.relaunch = self.app.clone();
            }
            (Work::Translating, Ok(_)) => {
                self.notice = None;
                self.status = Some("Spanish installed. Choose it in the menu (F1).".to_string());
            }
            (work, Ok((game, note))) => {
                if work == Work::Moving {
                    // From now on the player runs this one before any folder kept.
                    self.bundle = Some(game.clone());
                }
                self.choose(game);
                match note {
                    Some(note) => self.status = Some(note),
                    None if work == Work::Decrypting => {
                        self.status = Some("Decrypted. The game is ready to play.".to_string());
                    }
                    None => self.status = Some("The game is inside the app now.".to_string()),
                }
            }
        }
    }
}

/// The settings file: the one named, or `settings.txt` in the data folder `root` (see `gamedir::data_root`).
pub fn settings_file(named: Option<std::ffi::OsString>, root: Option<PathBuf>) -> Option<PathBuf> {
    named
        .map(PathBuf::from)
        .or_else(|| root.map(|r| r.join("settings.txt")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("muramasa-launcher-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn it_opens_on_the_game_folder_of_the_last_run() {
        let (data, game) = (scratch("data"), scratch("game"));
        gamedir::make_game(&game);
        let settings = data.join("settings.txt");
        remember(&settings, &game).unwrap();
        let launcher = Launcher::open(settings, None);
        assert_eq!(launcher.folder.as_deref(), Some(game.as_path()));
        assert!(launcher.can_play());
        let _ = std::fs::remove_dir_all(&data);
        let _ = std::fs::remove_dir_all(&game);
    }

    #[test]
    fn with_no_folder_there_is_nothing_to_play() {
        let data = scratch("empty");
        let mut launcher = Launcher::open(data.join("settings.txt"), None);
        assert!(launcher.folder.is_none() && !launcher.can_play());
        assert!(launcher.prepare_to_play().is_err());
        assert!(!data.join("game.txt").exists(), "nothing was kept");
        let _ = std::fs::remove_dir_all(&data);
    }

    #[test]
    fn a_folder_that_is_not_the_game_says_what_is_missing_and_cannot_be_played() {
        let (data, folder) = (scratch("data2"), scratch("not-game"));
        let mut launcher = Launcher::open(data.join("settings.txt"), None);
        launcher.choose(folder.clone());
        let check = launcher.check.as_ref().unwrap();
        assert!(
            !check.ready && check.says.starts_with("missing:"),
            "{}",
            check.says
        );
        assert!(!launcher.can_play());
        let _ = std::fs::remove_dir_all(&data);
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn playing_keeps_the_folder_for_the_player_and_blocks_a_second_play() {
        let (data, game) = (scratch("data3"), scratch("game3"));
        gamedir::make_game(&game);
        let settings = data.join("settings.txt");
        let mut launcher = Launcher::open(settings.clone(), None);
        launcher.choose(game.clone());
        assert_eq!(launcher.prepare_to_play(), Ok(game.clone()));
        assert_eq!(remembered_folder(&settings), Some(game.clone()));
        launcher.playing = true;
        assert!(!launcher.can_play(), "the game is already running");
        let _ = std::fs::remove_dir_all(&data);
        let _ = std::fs::remove_dir_all(&game);
    }

    #[test]
    fn the_settings_file_is_the_one_named_or_the_one_in_the_data_folder() {
        assert_eq!(
            settings_file(
                Some("/x/s.txt".into()),
                gamedir::data_root(None, Some("/Users/me".into()))
            ),
            Some(PathBuf::from("/x/s.txt"))
        );
        assert_eq!(
            settings_file(None, gamedir::data_root(None, Some("/Users/me".into()))),
            Some(PathBuf::from("/Users/me/.muramasa-mac/settings.txt"))
        );
        assert_eq!(
            settings_file(
                None,
                gamedir::data_root(Some("/g/recompdata".into()), Some("/Users/me".into()))
            ),
            Some(PathBuf::from("/g/recompdata/settings.txt"))
        );
        assert_eq!(settings_file(None, None), None);
    }

    #[test]
    fn a_folder_that_stopped_being_the_game_is_not_kept_and_says_why() {
        let (data, game) = (scratch("data4"), scratch("game4"));
        gamedir::make_game(&game);
        let settings = data.join("settings.txt");
        let mut launcher = Launcher::open(settings.clone(), None);
        launcher.choose(game.clone());
        assert!(launcher.can_play());
        std::fs::remove_file(game.join("patch0/NinPriPatch.cpk")).unwrap();
        let why = launcher.prepare_to_play().unwrap_err();
        assert!(why.starts_with("missing:"), "{why}");
        assert!(!launcher.can_play(), "the screen no longer offers Play");
        assert!(!data.join("game.txt").exists(), "nothing was kept");
        let _ = std::fs::remove_dir_all(&data);
        let _ = std::fs::remove_dir_all(&game);
    }

    #[test]
    fn add_ons_are_found_in_the_game_folder_and_a_folder_chosen_by_hand_wins() {
        let parent = scratch("addons");
        let game = parent.join("no add-on backup");
        gamedir::make_game(&game);
        let found = game.join("recomp/fs/addcont0");
        std::fs::create_dir_all(found.join("OBOROMURAMASAPK1")).unwrap();
        let mut launcher = Launcher::open(parent.join("settings.txt"), None);
        assert_eq!(launcher.addcont, None);
        launcher.choose(game);
        assert_eq!(
            launcher.addcont,
            Some(found),
            "the name of the folder does not matter"
        );
        let chosen = parent.join("mine");
        std::fs::create_dir_all(chosen.join("OBOROMURAMASAPK1")).unwrap();
        launcher.choose_addcont(chosen.clone());
        assert_eq!(launcher.addcont, Some(chosen.clone()));
        assert_eq!(launcher.notice, None);
        // The player reads it from the file kept beside the settings.
        assert_eq!(
            gamedir::remembered_addcont(launcher.settings_file()),
            Some(chosen)
        );
        let _ = std::fs::remove_dir_all(&parent);
    }

    #[test]
    fn a_folder_without_the_add_ons_is_refused_and_nothing_is_kept() {
        let parent = scratch("addons-no");
        let mut launcher = Launcher::open(parent.join("settings.txt"), None);
        launcher.choose_addcont(parent.clone());
        assert!(launcher
            .notice
            .as_deref()
            .unwrap()
            .contains("OBOROMURAMASAPK1"));
        assert_eq!(launcher.addcont, None);
        assert!(!parent.join("addcont.txt").exists());
        let _ = std::fs::remove_dir_all(&parent);
    }

    #[test]
    fn a_game_inside_the_app_is_the_one_shown_and_no_other_can_be_chosen() {
        let (data, inside, other) = (scratch("data5"), scratch("inside"), scratch("other"));
        gamedir::make_game(&inside);
        gamedir::make_game(&other);
        let mut launcher = Launcher::open(data.join("settings.txt"), Some(inside.clone()));
        assert_eq!(launcher.folder.as_deref(), Some(inside.as_path()));
        launcher.choose(other.clone());
        assert_eq!(
            launcher.folder.as_deref(),
            Some(inside.as_path()),
            "the player would run the one inside"
        );
        assert!(launcher
            .notice
            .as_deref()
            .unwrap()
            .contains("inside the app"));
        assert_eq!(launcher.prepare_to_play(), Ok(inside.clone()));
        let _ = std::fs::remove_dir_all(&data);
        let _ = std::fs::remove_dir_all(&inside);
        let _ = std::fs::remove_dir_all(&other);
    }

    #[test]
    fn once_the_game_inside_the_app_cannot_run_another_folder_can_be_chosen() {
        let (data, inside, other) = (scratch("data6"), scratch("inside2"), scratch("other2"));
        gamedir::make_game(&inside);
        gamedir::make_game(&other);
        let mut launcher = Launcher::open(data.join("settings.txt"), Some(inside.clone()));
        std::fs::remove_file(inside.join("patch0/NinPriPatch.cpk")).unwrap();
        launcher.choose(other.clone());
        assert_eq!(launcher.folder.as_deref(), Some(other.as_path()));
        assert!(launcher.can_play(), "the player will use this folder now");
        let _ = std::fs::remove_dir_all(&data);
        let _ = std::fs::remove_dir_all(&inside);
        let _ = std::fs::remove_dir_all(&other);
    }

    #[test]
    fn a_game_inside_the_app_that_works_again_is_the_one_played() {
        let (data, inside, other) = (scratch("data7"), scratch("inside3"), scratch("other3"));
        gamedir::make_game(&inside);
        gamedir::make_game(&other);
        let mut launcher = Launcher::open(data.join("settings.txt"), Some(inside.clone()));
        let patch = inside.join("patch0/NinPriPatch.cpk");
        let kept = std::fs::read(&patch).unwrap();
        std::fs::remove_file(&patch).unwrap();
        launcher.choose(other.clone());
        assert_eq!(launcher.folder.as_deref(), Some(other.as_path()));
        std::fs::write(&patch, kept).unwrap();
        assert_eq!(
            launcher.prepare_to_play(),
            Ok(inside.clone()),
            "what the player runs"
        );
        assert_eq!(launcher.folder.as_deref(), Some(inside.as_path()));
        let _ = std::fs::remove_dir_all(&data);
        let _ = std::fs::remove_dir_all(&inside);
        let _ = std::fs::remove_dir_all(&other);
    }

    #[test]
    fn the_add_on_folder_the_environment_names_is_the_one_shown() {
        let parent = scratch("addons-env");
        let (named, chosen) = (parent.join("named"), parent.join("chosen"));
        std::fs::create_dir_all(chosen.join("OBOROMURAMASAPK1")).unwrap();
        let mut launcher = Launcher::open(parent.join("settings.txt"), None);
        launcher.name_addcont(Some(named.clone()));
        assert_eq!(launcher.addcont, Some(named.clone()));
        launcher.choose_addcont(chosen.clone());
        assert_eq!(launcher.addcont, Some(named), "what the player will mount");
        assert!(launcher
            .notice
            .as_deref()
            .unwrap()
            .contains("MURAMASA_ADDCONT"));
        assert_eq!(
            gamedir::remembered_addcont(launcher.settings_file()),
            Some(chosen.clone()),
            "the choice is kept for when the variable is gone"
        );
        launcher.name_addcont(None);
        assert_eq!(launcher.addcont, Some(chosen));
        let _ = std::fs::remove_dir_all(&parent);
    }

    fn console_folder(name: &str) -> PathBuf {
        let dir = scratch(name);
        std::fs::create_dir_all(dir.join("app/PCSE00240/sce_pfs")).unwrap();
        dir
    }

    fn with_tool(launcher: &mut Launcher) {
        launcher.name_decrypt(Some("/bin/echo".to_string()));
    }

    #[test]
    fn the_consoles_folder_is_decrypted_with_the_tool_into_a_folder_beside_the_settings() {
        let (data, console) = (scratch("dec-data"), console_folder("dec-console"));
        let mut launcher = Launcher::open(data.join("settings.txt"), None);
        launcher.choose(console.clone());
        assert!(launcher.console && !launcher.can_decrypt(), "no tool yet");
        assert!(launcher.decrypt_job().is_none());
        with_tool(&mut launcher);
        assert!(launcher.can_decrypt());
        let job = launcher.decrypt_job().expect("a job");
        assert_eq!(
            job,
            Job::Decrypt {
                tool: PathBuf::from("/bin/echo"),
                folder: console,
                out: data.join("game"),
            }
        );
        assert_eq!(launcher.working, Some(Work::Decrypting));
        assert!(launcher.decrypt_job().is_none(), "one at a time");
    }

    #[test]
    fn while_work_runs_nothing_is_chosen_nor_played() {
        let (data, console, game) = (
            scratch("busy-data"),
            console_folder("busy-console"),
            scratch("busy-game"),
        );
        gamedir::make_game(&game);
        let mut launcher = Launcher::open(data.join("settings.txt"), None);
        with_tool(&mut launcher);
        launcher.choose(console.clone());
        launcher.decrypt_job().unwrap();
        launcher.choose(game);
        assert_eq!(launcher.folder.as_deref(), Some(console.as_path()));
        assert!(!launcher.can_play());
        assert!(launcher.status.is_some());
    }

    #[test]
    fn a_decrypted_game_is_chosen_and_ready_when_the_tool_is_done() {
        let (data, out) = (scratch("done-data"), scratch("done-out"));
        gamedir::make_game(&out);
        let mut launcher = Launcher::open(data.join("settings.txt"), None);
        launcher.working = Some(Work::Decrypting);
        launcher.finish(Done {
            work: Work::Decrypting,
            result: Ok((out.clone(), None)),
        });
        assert_eq!(launcher.folder.as_deref(), Some(out.as_path()));
        assert!(launcher.can_play() && launcher.working.is_none());
        assert_eq!(
            launcher.status.as_deref(),
            Some("Decrypted. The game is ready to play.")
        );
        assert!(launcher.notice.is_none());
    }

    #[test]
    fn a_failed_job_is_told_by_what_it_was() {
        let data = scratch("fail-data");
        for (work, says) in [
            (Work::Decrypting, "Decrypting failed: no"),
            (Work::Moving, "Moving failed: no"),
            (Work::Translating, "The translation was not installed: no"),
        ] {
            let mut launcher = Launcher::open(data.join("settings.txt"), None);
            launcher.working = Some(work);
            launcher.finish(Done {
                work,
                result: Err("no".to_string()),
            });
            assert_eq!(launcher.notice.as_deref(), Some(says));
            assert!(launcher.working.is_none() && launcher.status.is_none());
        }
    }

    #[test]
    fn the_game_is_moved_into_the_app_unless_it_is_there() {
        let (data, game, inside) = (
            scratch("mv-data"),
            scratch("mv-game"),
            scratch("mv-app").join("game"),
        );
        gamedir::make_game(&game);
        let mut launcher = Launcher::open(data.join("settings.txt"), None);
        launcher.choose(game.clone());
        assert!(!launcher.can_move(), "the program is not an app");
        launcher.use_bundle_folder(Some(inside.clone()));
        assert!(launcher.can_move());
        assert_eq!(
            launcher.move_job(),
            Some(Job::Move {
                folder: game,
                inside: inside.clone(),
                addcont: None,
                settings: data.join("settings.txt"),
            })
        );
        // The move is done: the game inside is the one that runs from now on, and it cannot be moved again.
        launcher.finish(Done {
            work: Work::Moving,
            result: Ok((inside.clone(), None)),
        });
        assert!(!launcher.can_move());
        assert_eq!(
            launcher.status.as_deref(),
            Some("The game is inside the app now.")
        );
    }

    #[test]
    fn an_add_on_folder_chosen_inside_the_game_goes_with_the_move_by_its_place_in_it() {
        let (data, game, outside) = (scratch("ma-data"), scratch("ma-game"), scratch("ma-dlc"));
        gamedir::make_game(&game);
        let inside_game = game.join("custom-dlc");
        std::fs::create_dir_all(inside_game.join("OBOROMURAMASAPK1")).unwrap();
        std::fs::create_dir_all(outside.join("OBOROMURAMASAPK1")).unwrap();
        let mut launcher = Launcher::open(data.join("settings.txt"), None);
        launcher.use_bundle_folder(Some(data.join("app").join("game")));
        launcher.choose(game.clone());
        launcher.choose_addcont(inside_game);
        let Some(Job::Move { addcont, .. }) = launcher.move_job() else {
            panic!("a move job");
        };
        assert_eq!(addcont, Some(PathBuf::from("custom-dlc")));
        // One that is outside the game stays where it is: nothing is carried.
        launcher.finish(Done {
            work: Work::Moving,
            result: Err("no".to_string()),
        });
        launcher.choose_addcont(outside);
        let Some(Job::Move { addcont, .. }) = launcher.move_job() else {
            panic!("a move job");
        };
        assert_eq!(addcont, None);
    }

    #[test]
    fn a_move_is_refused_when_the_environment_names_an_add_on_folder_inside_the_game() {
        let (data, game, outside) = (scratch("env-data"), scratch("env-game"), scratch("env-dlc"));
        gamedir::make_game(&game);
        let mut launcher = Launcher::open(data.join("settings.txt"), None);
        launcher.use_bundle_folder(Some(data.join("app").join("game")));
        launcher.choose(game.clone());
        launcher.name_addcont(Some(game.join("custom-dlc")));
        assert!(launcher.move_job().is_none() && launcher.working.is_none());
        let said = launcher.notice.clone().unwrap();
        assert!(
            said.contains("MURAMASA_ADDCONT") && said.contains("change it first"),
            "{said}"
        );
        assert!(game.exists(), "nothing was touched");
        // A folder outside the game is no reason to refuse.
        launcher.name_addcont(Some(outside));
        assert!(launcher.move_job().is_some());
    }

    #[test]
    fn the_translation_is_offered_once_for_a_game_that_is_ready() {
        let (data, game) = (scratch("tr-data"), scratch("tr-game"));
        gamedir::make_game(&game);
        let settings = data.join("settings.txt");
        let mut launcher = Launcher::open(settings.clone(), None);
        assert!(!launcher.can_translate(), "no game yet");
        launcher.choose(game.clone());
        assert!(launcher.can_translate());
        let patch = scratch("tr-patch");
        let Some(Job::Translate {
            source,
            destination,
            ..
        }) = launcher.translate_job(patch)
        else {
            panic!("a translate job");
        };
        assert!(source.ends_with("NinPriPatch.cpk"));
        assert_eq!(destination, data.join("lang").join("es"));
        launcher.finish(Done {
            work: Work::Translating,
            result: Ok((game, None)),
        });
        // Installed: the file is where the player reads it, and it is not offered again.
        std::fs::create_dir_all(&destination).unwrap();
        std::fs::write(destination.join("NinPriPatch.cpk"), b"x").unwrap();
        assert!(launcher.spanish() && !launcher.can_translate());
    }

    #[test]
    fn closing_the_window_waits_for_the_work_that_runs() {
        let (data, game) = (scratch("close-data"), scratch("close-game"));
        gamedir::make_game(&game);
        let mut launcher = Launcher::open(data.join("settings.txt"), None);
        assert!(launcher.may_close(), "nothing runs: it closes");
        launcher.use_bundle_folder(Some(data.join("app").join("game")));
        launcher.choose(game);
        launcher.move_job().unwrap();
        assert!(!launcher.may_close(), "a move is running");
        assert!(!launcher.closing(), "not before the work is done");
        launcher.finish(Done {
            work: Work::Moving,
            result: Err("no".to_string()),
        });
        assert!(launcher.closing(), "now it is");
    }

    #[test]
    fn the_missing_tool_is_told_only_when_nothing_runs() {
        let (data, console) = (scratch("mt-data"), console_folder("mt-console"));
        let mut launcher = Launcher::open(data.join("settings.txt"), None);
        launcher.choose(console);
        assert!(launcher.missing_tool());
        with_tool(&mut launcher);
        assert!(!launcher.missing_tool());
        launcher.decrypt_job().unwrap();
        // The tool is running: it is there, and the screen must not say it is not.
        assert!(!launcher.missing_tool() && !launcher.can_decrypt());
    }

    #[test]
    fn a_finished_translation_clears_the_notice_that_was_waiting() {
        let (data, game) = (scratch("tn-data"), scratch("tn-game"));
        gamedir::make_game(&game);
        let mut launcher = Launcher::open(data.join("settings.txt"), None);
        launcher.choose(game.clone());
        launcher.translate_job(scratch("tn-patch")).unwrap();
        // Enter during the work told the player there was nothing to play.
        launcher.notice = Some("There is no game to play yet".to_string());
        launcher.finish(Done {
            work: Work::Translating,
            result: Ok((game, None)),
        });
        assert!(launcher.notice.is_none());
        assert!(launcher.status.is_some());
    }

    #[test]
    fn choosing_an_action_waits_for_a_key_and_the_next_one_is_its() {
        use winit::keyboard::KeyCode;
        let data = scratch("rebind");
        let mut launcher = Launcher::open(data.join("settings.txt"), None);
        launcher.rebind(0, false);
        assert_eq!(
            launcher.rebinding,
            Some(Waiting {
                action: 0,
                pad: false
            })
        );
        launcher.capture_key(KeyCode::Space);
        assert_eq!(launcher.rebinding, None);
        assert_eq!(
            launcher.prefs.settings.bindings.key(KeyCode::Space),
            settings::button::CROSS
        );
        // With none waiting, a key does nothing.
        let before = launcher.prefs.settings.clone();
        launcher.capture_key(KeyCode::KeyP);
        assert_eq!(launcher.prefs.settings, before);
        let _ = std::fs::remove_dir_all(&data);
    }

    #[test]
    fn escape_cancels_and_a_key_that_cannot_be_used_is_asked_again() {
        use winit::keyboard::KeyCode;
        let data = scratch("cancel");
        let mut launcher = Launcher::open(data.join("settings.txt"), None);
        let before = launcher.prefs.settings.clone();
        launcher.rebind(3, false);
        launcher.capture_key(KeyCode::F1);
        assert_eq!(
            launcher.rebinding,
            Some(Waiting {
                action: 3,
                pad: false
            }),
            "F1 is the player's: still waiting"
        );
        assert!(launcher
            .notice
            .as_deref()
            .is_some_and(|n| n.contains("cannot be used")));
        launcher.capture_key(KeyCode::Escape);
        assert_eq!(launcher.rebinding, None);
        assert_eq!(launcher.prefs.settings, before);
        // Choosing the action that waits cancels it too.
        launcher.rebind(3, false);
        launcher.rebind(3, false);
        assert_eq!(launcher.rebinding, None);
        let _ = std::fs::remove_dir_all(&data);
    }

    #[test]
    fn restoring_the_controls_stops_the_wait_and_puts_the_defaults_back() {
        use winit::keyboard::KeyCode;
        let data = scratch("restore-controls");
        let mut launcher = Launcher::open(data.join("settings.txt"), None);
        launcher.rebind(0, false);
        launcher.capture_key(KeyCode::Space);
        launcher.rebind(1, false);
        launcher.restore_controls();
        assert_eq!(launcher.rebinding, None);
        assert_eq!(
            launcher.prefs.settings.bindings,
            settings::bindings::Bindings::default()
        );
        let _ = std::fs::remove_dir_all(&data);
    }

    #[test]
    fn the_save_folder_says_what_it_holds_and_is_made_to_be_opened() {
        let data = scratch("saves");
        let mut launcher = Launcher::open(data.join("settings.txt"), None);
        assert!(launcher.saves_say().contains("not known"));
        assert_eq!(launcher.savedata_to_open(), None);
        let saves = data.join("savedata");
        launcher.use_savedata(Some(saves.clone()));
        assert_eq!(launcher.saves_say(), "Nothing saved yet.");
        assert_eq!(launcher.savedata_to_open(), Some(saves.clone()));
        assert!(saves.is_dir());
        std::fs::create_dir_all(saves.join("files")).unwrap();
        std::fs::write(saves.join("files").join("slot0"), b"x").unwrap();
        assert_eq!(launcher.saves_say(), "1 saved file.");
        std::fs::write(saves.join("files").join("slot1"), b"x").unwrap();
        assert_eq!(launcher.saves_say(), "2 saved files.");
        let _ = std::fs::remove_dir_all(&data);
    }

    #[test]
    fn a_save_folder_that_cannot_be_made_is_told() {
        let data = scratch("saves-bad");
        let blocked = data.join("blocked");
        std::fs::write(&blocked, b"a file").unwrap();
        let mut launcher = Launcher::open(data.join("settings.txt"), None);
        launcher.use_savedata(Some(blocked.join("savedata")));
        assert_eq!(launcher.savedata_to_open(), None);
        assert!(launcher
            .notice
            .as_deref()
            .is_some_and(|n| n.contains("Could not make")));
        let _ = std::fs::remove_dir_all(&data);
    }

    #[test]
    fn a_save_folder_that_cannot_be_read_is_not_called_empty() {
        let data = scratch("saves-unreadable");
        let mut launcher = Launcher::open(data.join("settings.txt"), None);
        launcher.use_savedata(Some(data.join("savedata")));
        assert_eq!(launcher.saves_say(), "Nothing saved yet.", "not made yet");
        std::fs::create_dir_all(data.join("savedata")).unwrap();
        // `files` is a file, not a folder: reading it fails with something other than "not found".
        std::fs::write(data.join("savedata/files"), b"x").unwrap();
        assert!(
            launcher
                .saves_say()
                .starts_with("The saves could not be read"),
            "{}",
            launcher.saves_say()
        );
        let _ = std::fs::remove_dir_all(&data);
    }

    #[test]
    fn a_controller_button_is_waited_for_only_with_a_controller_and_the_next_one_is_the_actions() {
        use winit::keyboard::KeyCode;
        let data = scratch("rebind-pad");
        let mut launcher = Launcher::open(data.join("settings.txt"), None);
        launcher.rebind(2, true);
        assert_eq!(
            launcher.rebinding, None,
            "no controller to press a button on"
        );
        assert_eq!(
            launcher.notice.as_deref(),
            Some("No controller is connected.")
        );
        launcher.controller = Some(settings::Controller::PlayStation);
        launcher.rebind(2, true);
        assert_eq!(
            launcher.rebinding,
            Some(Waiting {
                action: 2,
                pad: true
            })
        );
        // A key is not a button: it changes nothing, but Escape gives up.
        let before = launcher.prefs.settings.clone();
        launcher.capture_key(KeyCode::Space);
        assert_eq!(launcher.prefs.settings, before);
        assert!(launcher.rebinding.is_some());
        launcher.capture_pad(gilrs::Button::Mode);
        assert!(
            launcher.rebinding.is_some(),
            "the Home button cannot be mapped: asked again"
        );
        launcher.capture_pad(gilrs::Button::LeftThumb);
        assert_eq!(launcher.rebinding, None);
        assert_eq!(
            launcher
                .prefs
                .settings
                .bindings
                .pad(gilrs::Button::LeftThumb),
            settings::button::SQUARE
        );
        launcher.rebind(2, true);
        launcher.capture_key(KeyCode::Escape);
        assert_eq!(launcher.rebinding, None);
        // With an action waiting for a key, a controller button does nothing.
        launcher.rebind(0, false);
        let before = launcher.prefs.settings.clone();
        launcher.capture_pad(gilrs::Button::South);
        assert_eq!(launcher.prefs.settings, before);
        let _ = std::fs::remove_dir_all(&data);
    }

    #[test]
    fn losing_focus_ends_the_wait_for_a_button_but_not_for_a_key() {
        let data = scratch("focus");
        let mut launcher = Launcher::open(data.join("settings.txt"), None);
        launcher.controller = Some(settings::Controller::PlayStation);
        launcher.rebind(3, true);
        launcher.lose_focus();
        assert_eq!(launcher.rebinding, None);
        let before = launcher.prefs.settings.clone();
        launcher.capture_pad(gilrs::Button::East);
        assert_eq!(
            launcher.prefs.settings, before,
            "a press elsewhere binds nothing"
        );
        launcher.rebind(3, false);
        launcher.lose_focus();
        assert!(
            launcher.rebinding.is_some(),
            "a key wait stays: keys only arrive with the focus"
        );
        let _ = std::fs::remove_dir_all(&data);
    }

    #[test]
    fn the_screens_and_outputs_the_window_listed_are_what_the_arrows_choose_from() {
        let data = scratch("lists");
        let mut launcher = Launcher::open(data.join("settings.txt"), None);
        launcher.adjust(Setting::Monitor, true);
        assert_eq!(
            launcher.prefs.settings.monitor, None,
            "no screens listed yet"
        );
        launcher.monitors = vec!["Built-in".to_string()];
        launcher.outputs = vec!["Speakers".to_string(), "Headphones".to_string()];
        launcher.adjust(Setting::Monitor, true);
        assert_eq!(launcher.prefs.settings.monitor.as_deref(), Some("Built-in"));
        launcher.adjust(Setting::AudioDevice, false);
        assert_eq!(
            launcher.prefs.settings.audio_device.as_deref(),
            Some("Headphones")
        );
        let _ = std::fs::remove_dir_all(&data);
    }

    #[test]
    fn the_action_in_view_is_the_one_waiting_else_the_one_the_pointer_was_last_on() {
        let data = scratch("in-view");
        let mut launcher = Launcher::open(data.join("settings.txt"), None);
        assert_eq!(launcher.in_view(), None);
        assert!(launcher.look_at(Some(4)));
        assert!(!launcher.look_at(Some(4)), "nothing changed");
        assert!(
            !launcher.look_at(None),
            "leaving the boxes keeps the last one in view"
        );
        assert_eq!(launcher.in_view(), Some(4));
        launcher.rebind(7, false);
        assert_eq!(launcher.in_view(), Some(7));
        launcher.rebinding = None;
        assert_eq!(launcher.in_view(), Some(4));
        let _ = std::fs::remove_dir_all(&data);
    }

    /// A pack `name` of one picture in the packs folder beside `settings`.
    fn make_pack(settings: &Path, name: &str) {
        // Beside the settings, so that no two tests share the folder the pack is made from.
        let from = settings
            .parent()
            .expect("a settings file has a folder")
            .join(format!("pack-src-{name}"));
        let _ = std::fs::remove_dir_all(&from);
        std::fs::create_dir_all(&from).unwrap();
        std::fs::write(from.join("00000000000000ab_1x1_1x1.rgba"), [3u8; 4]).unwrap();
        let out = provision::texpack::folder(settings)
            .join(format!("{name}.{}", provision::texpack::EXTENSION));
        provision::texpack::pack(&from, &out).unwrap();
    }

    #[test]
    fn choosing_a_pack_unpacks_it_and_choosing_another_takes_the_first_one_away() {
        let data = scratch("packs");
        let settings = data.join("settings.txt");
        make_pack(&settings, "a-look");
        make_pack(&settings, "b-look");
        let mut launcher = Launcher::open(settings.clone(), None);
        launcher.refresh_packs();
        assert_eq!(launcher.packs, ["a-look", "b-look"]);
        // Original -> a-look.
        let Some(Job::Textures { unpack, remove, .. }) =
            launcher.adjust(Setting::TexturePack, true)
        else {
            panic!("a job to unpack");
        };
        assert_eq!(launcher.working, Some(Work::Textures));
        assert!(remove.is_empty());
        let (pack, folder) = unpack.unwrap();
        assert_eq!(folder, settings::texture_pack_dir(&settings, "a-look"));
        assert!(pack.ends_with("packs/a-look.muratex"));
        assert_eq!(
            launcher.prefs.settings.texture_pack.as_deref(),
            Some("a-look")
        );
        let done = crate::work::run(Job::Textures {
            unpack: Some((pack, folder.clone())),
            remove,
            adopt: None,
            says: "ready".to_string(),
        });
        launcher.finish(done);
        assert_eq!(launcher.status.as_deref(), Some("ready"));
        assert!(folder.join("00000000000000ab_1x1_1x1.rgba").is_file());
        // a-look -> b-look: b-look is unpacked and a-look's folder goes, since its file keeps it.
        let Some(Job::Textures { unpack, remove, .. }) =
            launcher.adjust(Setting::TexturePack, true)
        else {
            panic!("a job to unpack");
        };
        assert_eq!(
            remove,
            [(
                folder.parent().unwrap().to_path_buf(),
                provision::texpack::folder(&settings).join("a-look.muratex")
            )]
        );
        assert_eq!(
            unpack.unwrap().1,
            settings::texture_pack_dir(&settings, "b-look")
        );
    }

    #[test]
    fn a_pack_already_unpacked_needs_no_job_and_what_no_pack_file_keeps_is_not_removed() {
        let data = scratch("packs-kept");
        let settings = data.join("settings.txt");
        make_pack(&settings, "a-look");
        // A folder of pictures with no pack file behind it: it is the only copy.
        let lone = settings::texture_pack_dir(&settings, "only-copy");
        std::fs::create_dir_all(&lone).unwrap();
        let there = settings::texture_pack_dir(&settings, "a-look");
        std::fs::create_dir_all(&there).unwrap();
        let mut launcher = Launcher::open(settings.clone(), None);
        launcher.refresh_packs();
        assert!(
            launcher.adjust(Setting::TexturePack, true).is_none(),
            "already unpacked"
        );
        assert_eq!(launcher.working, None);
        // Back to the original: a-look's folder goes (its file keeps it); the lone copy stays.
        let Some(Job::Textures { unpack, remove, .. }) =
            launcher.adjust(Setting::TexturePack, false)
        else {
            panic!("a job to remove");
        };
        assert!(unpack.is_none());
        assert_eq!(
            remove,
            [(
                there.parent().unwrap().to_path_buf(),
                provision::texpack::folder(&settings).join("a-look.muratex")
            )]
        );
        assert!(lone.is_dir());
    }

    #[test]
    fn a_pack_that_cannot_be_unpacked_is_told_and_the_choice_goes_back_to_the_original() {
        let data = scratch("packs-bad");
        let settings = data.join("settings.txt");
        let packs = provision::texpack::folder(&settings);
        std::fs::create_dir_all(&packs).unwrap();
        std::fs::write(packs.join("broken.muratex"), b"not a zip").unwrap();
        let mut launcher = Launcher::open(settings.clone(), None);
        launcher.refresh_packs();
        let Some(job) = launcher.adjust(Setting::TexturePack, true) else {
            panic!("a job to unpack");
        };
        launcher.finish(crate::work::run(job));
        assert!(launcher
            .notice
            .as_deref()
            .is_some_and(|n| n.starts_with("The textures were not unpacked:")));
        assert_eq!(launcher.prefs.settings.texture_pack, None);
        assert!(!std::fs::read_to_string(&settings)
            .unwrap()
            .contains("texture_pack"));
    }

    #[test]
    fn a_pack_is_not_chosen_while_something_else_runs() {
        let data = scratch("packs-busy");
        let settings = data.join("settings.txt");
        make_pack(&settings, "a-look");
        let mut launcher = Launcher::open(settings, None);
        launcher.refresh_packs();
        launcher.working = Some(Work::Moving);
        assert!(launcher.adjust(Setting::TexturePack, true).is_none());
        assert_eq!(launcher.prefs.settings.texture_pack, None);
    }
    #[test]
    fn adding_a_pack_copies_it_chooses_it_and_unpacks_it() {
        let data = scratch("packs-add");
        let settings = data.join("settings.txt");
        let elsewhere = scratch("packs-add-from").join("settings.txt");
        make_pack(&elsewhere, "my-look");
        let file = provision::texpack::folder(&elsewhere).join("my-look.muratex");
        let mut launcher = Launcher::open(settings.clone(), None);
        let Some(Job::Textures { unpack, adopt, .. }) = launcher.add_pack(&file) else {
            panic!("a job to unpack");
        };
        let target = provision::texpack::folder(&settings).join("my-look.muratex");
        let staged = provision::texpack::folder(&settings).join("my-look.muratex.new");
        assert!(staged.is_file(), "the copy waits until it has unpacked");
        assert!(!target.exists());
        assert_eq!(adopt, Some((staged.clone(), target)));
        assert!(file.is_file(), "the original is left where it was");
        assert_eq!(
            launcher.prefs.settings.texture_pack.as_deref(),
            Some("my-look")
        );
        assert_eq!(
            unpack,
            Some((staged, settings::texture_pack_dir(&settings, "my-look")))
        );
        assert_eq!(launcher.working, Some(Work::Textures));
    }

    #[test]
    fn a_file_that_is_not_a_pack_is_refused_and_nothing_changes() {
        let data = scratch("packs-refuse");
        let settings = data.join("settings.txt");
        let other = data.join("notes.txt");
        std::fs::write(&other, "x").unwrap();
        let mut launcher = Launcher::open(settings.clone(), None);
        assert!(launcher.add_pack(&other).is_none());
        assert!(launcher
            .notice
            .as_deref()
            .is_some_and(|n| n.contains("not a texture pack")));
        assert_eq!(launcher.prefs.settings.texture_pack, None);
        assert!(!provision::texpack::folder(&settings).exists());
        // Nor while something else runs.
        launcher.working = Some(Work::Moving);
        assert!(launcher.add_pack(&other).is_none());
    }

    #[test]
    fn a_pack_added_that_does_not_unpack_leaves_the_working_one_as_it_was() {
        let data = scratch("packs-corrupt");
        let settings = data.join("settings.txt");
        make_pack(&settings, "a-look");
        let kept = provision::texpack::folder(&settings).join("a-look.muratex");
        let before = std::fs::read(&kept).unwrap();
        let folder = settings::texture_pack_dir(&settings, "a-look");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("old.rgba"), "old").unwrap();
        let broken = data.join("a-look.muratex");
        std::fs::write(&broken, "not a zip").unwrap();
        let mut launcher = Launcher::open(settings.clone(), None);
        launcher.refresh_packs();
        let job = launcher.add_pack(&broken).expect("a job");
        let done = crate::work::run(job);
        assert!(done.result.is_err());
        launcher.finish(done);
        assert_eq!(
            std::fs::read(&kept).unwrap(),
            before,
            "the old pack is kept"
        );
        assert!(folder.join("old.rgba").is_file(), "its pictures are kept");
        assert!(
            !kept.with_extension("muratex.new").exists(),
            "the copy is gone"
        );
        assert_eq!(launcher.prefs.settings.texture_pack, None);
    }

    #[test]
    fn a_pack_added_that_unpacks_takes_its_place_among_the_packs() {
        let data = scratch("packs-adopt");
        let settings = data.join("settings.txt");
        let elsewhere = scratch("packs-adopt-from").join("settings.txt");
        make_pack(&elsewhere, "my-look");
        let file = provision::texpack::folder(&elsewhere).join("my-look.muratex");
        let mut launcher = Launcher::open(settings.clone(), None);
        let done = crate::work::run(launcher.add_pack(&file).expect("a job"));
        launcher.finish(done);
        let kept = provision::texpack::folder(&settings);
        assert!(kept.join("my-look.muratex").is_file());
        assert!(!kept.join("my-look.muratex.new").exists());
        assert_eq!(launcher.packs, ["my-look"]);
        assert!(settings::texture_pack_dir(&settings, "my-look")
            .join("00000000000000ab_1x1_1x1.rgba")
            .is_file());
    }

    #[test]
    fn a_folder_is_not_removed_when_its_pack_file_is_gone_by_the_time_the_job_runs() {
        let data = scratch("packs-gone");
        let dir = data.join("plugins/a-look");
        std::fs::create_dir_all(dir.join("textures")).unwrap();
        let done = crate::work::run(Job::Textures {
            unpack: None,
            remove: vec![(dir.clone(), data.join("packs/a-look.muratex"))],
            adopt: None,
            says: String::new(),
        });
        assert!(done.result.is_ok());
        assert!(dir.join("textures").is_dir(), "it may be the only copy");
    }

    #[test]
    fn a_pack_that_fails_while_the_window_closes_is_still_taken_off_the_settings() {
        let data = scratch("packs-closing");
        let settings = data.join("settings.txt");
        let mut launcher = Launcher::open(settings.clone(), None);
        launcher.prefs.set_texture_pack(Some("bad".to_string()));
        launcher.closing = true;
        launcher.finish(Done {
            work: Work::Textures,
            result: Err("broken".to_string()),
        });
        assert_eq!(launcher.prefs.settings.texture_pack, None);
        assert!(!std::fs::read_to_string(&settings)
            .unwrap_or_default()
            .contains("texture_pack"));
    }

    #[test]
    fn a_choice_that_could_not_be_saved_is_told_instead_of_textures_ready() {
        let data = scratch("packs-unsaved");
        let mut launcher = Launcher::open(data.join("settings.txt"), None);
        launcher.prefs.failed = Some("Could not save the settings: read-only".to_string());
        launcher.finish(Done {
            work: Work::Textures,
            result: Ok((PathBuf::new(), Some("Textures ready: a.".to_string()))),
        });
        assert!(launcher
            .notice
            .as_deref()
            .is_some_and(|n| n.contains("Could not save")));
        assert_eq!(launcher.status, None);
    }

    #[test]
    fn adding_a_pack_again_unpacks_it_anew_and_the_old_pictures_go_only_then() {
        let data = scratch("packs-again");
        let settings = data.join("settings.txt");
        make_pack(&settings, "a-look");
        let file = provision::texpack::folder(&settings).join("a-look.muratex");
        let stale = settings::texture_pack_dir(&settings, "a-look");
        std::fs::create_dir_all(&stale).unwrap();
        std::fs::write(stale.join("old.rgba"), "old").unwrap();
        let mut launcher = Launcher::open(settings, None);
        let job = launcher
            .add_pack(&file)
            .expect("a job even with the folder there");
        assert!(
            stale.join("old.rgba").is_file(),
            "nothing is removed before the job"
        );
        let done = crate::work::run(job);
        assert!(done.result.is_ok());
        assert!(!stale.join("old.rgba").exists());
        assert!(stale.join("00000000000000ab_1x1_1x1.rgba").is_file());
    }

    fn release(version: &str) -> provision::update::Release {
        provision::update::Release {
            version: version.to_string(),
            url: "https://github.com/x".to_string(),
            size: 1,
            sha256: "0".repeat(64),
            page: provision::update::PAGE.to_string(),
        }
    }

    #[test]
    fn what_github_says_is_a_newer_version_only_when_it_is_newer_than_the_one_running() {
        let mut launcher = Launcher::open(scratch("news").join("settings.txt"), None);
        launcher.version = "0.1.0".to_string();
        assert_eq!(launcher.news, News::Unknown);
        assert!(launcher.begin_check());
        assert!(!launcher.begin_check(), "one look at a time");
        launcher.checked(Ok(release("0.1.0")));
        assert_eq!(launcher.news, News::Latest);
        launcher.checked(Ok(release("0.0.9")));
        assert_eq!(
            launcher.news,
            News::Latest,
            "an older release is not an update"
        );
        launcher.checked(Ok(release("0.2.0")));
        assert_eq!(launcher.newer().map(|r| r.version.as_str()), Some("0.2.0"));
        launcher.checked(Err("Could not reach GitHub".to_string()));
        assert_eq!(
            launcher.news,
            News::Failed("Could not reach GitHub".to_string())
        );
        assert!(launcher.newer().is_none());
    }

    #[test]
    fn an_update_installs_only_from_an_application_and_only_when_nothing_else_runs() {
        let mut launcher = Launcher::open(scratch("install").join("settings.txt"), None);
        launcher.version = "0.1.0".to_string();
        launcher.checked(Ok(release("0.2.0")));
        // Run from the source tree: there is no application to replace.
        assert!(!launcher.can_install());
        assert!(launcher.install_job().is_none());
        let app = PathBuf::from("/Apps/Muramasa Mac.app");
        launcher.set_app_for_test(Some(app.clone()));
        launcher.working = Some(Work::Moving);
        assert!(
            launcher.install_job().is_none(),
            "not while something else runs"
        );
        launcher.working = None;
        launcher.playing = true;
        assert!(launcher.install_job().is_none(), "not while the game runs");
        launcher.playing = false;
        let Some(Job::Install { app: at, release }) = launcher.install_job() else {
            panic!("a job to install");
        };
        assert_eq!((at, release.version.as_str()), (app, "0.2.0"));
        assert_eq!(launcher.working, Some(Work::Updating));
        assert!(launcher
            .status
            .as_deref()
            .is_some_and(|s| s.contains("Downloading")));
    }

    #[test]
    fn an_update_that_worked_opens_the_new_application_and_one_that_failed_says_why() {
        let mut launcher = Launcher::open(scratch("updated").join("settings.txt"), None);
        let app = PathBuf::from("/Apps/Muramasa Mac.app");
        launcher.set_app_for_test(Some(app.clone()));
        launcher.working = Some(Work::Updating);
        launcher.finish(Done {
            work: Work::Updating,
            result: Err("The download failed: offline".to_string()),
        });
        assert_eq!(launcher.relaunch, None);
        assert_eq!(launcher.working, None);
        assert_eq!(
            launcher.notice.as_deref(),
            Some("The update was not installed: The download failed: offline")
        );
        launcher.working = Some(Work::Updating);
        launcher.finish(Done {
            work: Work::Updating,
            result: Ok((
                PathBuf::new(),
                Some("Updated to 0.2.0. Opening it…".to_string()),
            )),
        });
        assert_eq!(launcher.relaunch, Some(app));
        assert_eq!(launcher.notice, None);
    }

    #[test]
    fn the_look_for_updates_at_start_follows_the_setting() {
        let data = scratch("check-start");
        let settings = data.join("settings.txt");
        let mut launcher = Launcher::open(settings.clone(), None);
        assert!(launcher.check_at_start(), "on until it is turned off");
        let changed = launcher
            .prefs
            .adjust(Setting::CheckUpdates, true, &Env::default());
        assert!(changed);
        assert!(!launcher.check_at_start());
        assert!(std::fs::read_to_string(&settings)
            .unwrap()
            .contains("check_updates=false"));
        assert!(
            !Launcher::open(settings, None).check_at_start(),
            "and it is kept"
        );
    }

    #[test]
    fn under_recomplauncher_the_application_never_updates_itself() {
        let data = scratch("managed");
        let mut launcher = Launcher::open(data.join("settings.txt"), None);
        launcher.managed = true;
        assert!(
            launcher.check_at_start() == false,
            "no look at start, whatever the setting says"
        );
        assert!(!launcher.begin_check(), "nor a look by hand");
        assert_eq!(launcher.news, News::Unknown);
        launcher.news = News::Newer(provision::update::Release {
            version: "9.9.9".to_string(),
            url: "https://github.com/x/y".to_string(),
            size: 1,
            sha256: "0".repeat(64),
            page: "https://github.com/x/y".to_string(),
        });
        launcher.set_app_for_test(Some(PathBuf::from("/Applications/Muramasa Mac.app")));
        assert!(!launcher.can_install());
        assert!(launcher.install_job().is_none());
        launcher.managed = false;
        assert!(
            launcher.can_install(),
            "and it can again when it runs alone"
        );
    }
}
