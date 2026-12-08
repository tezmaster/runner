use std::path::PathBuf;

use clap::{Args, Parser, Subcommand, ValueEnum};
use serde_json::{json, Value};

#[derive(Parser, Debug)]
#[command(
    name = "runner",
    bin_name = "runner",
    about = "Operate Runner missions, crews, roles, projects, and chats.",
    version,
    disable_help_subcommand = true
)]
pub struct Cli {
    /// Print the tool result as exact JSON.
    #[arg(long, global = true, conflicts_with = "quiet")]
    pub(super) json: bool,
    /// Print only result IDs.
    #[arg(short = 'q', global = true, conflicts_with = "json")]
    pub(super) quiet: bool,
    #[command(subcommand)]
    pub(super) command: Command,
}

#[derive(Subcommand, Debug)]
pub(super) enum Command {
    /// Connect this computer to your remote access account.
    Remote {
        #[command(subcommand)]
        command: crate::remote::RemoteCommand,
    },
    #[command(hide = true)]
    Hook {
        #[command(subcommand)]
        command: runner_cli::hook::Command,
    },
    /// Inspect or stop the local daemon.
    Daemon {
        #[command(subcommand)]
        command: DaemonCommand,
    },
    /// Check whether Runner is running.
    Status,
    /// Manage projects.
    Project {
        #[command(subcommand)]
        command: ProjectCommand,
    },
    /// Manage git worktrees.
    Worktree {
        #[command(subcommand)]
        command: WorktreeCommand,
    },
    /// Manage reusable agent roles.
    Role {
        #[command(subcommand)]
        command: RoleCommand,
    },
    /// Manage crews and their slots.
    Crew {
        #[command(subcommand)]
        command: CrewCommand,
    },
    /// Manage crew missions.
    Mission {
        #[command(subcommand)]
        command: MissionCommand,
    },
    /// Manage standing crews (durable owners for recurring work).
    Standing {
        #[command(subcommand)]
        command: StandingCommand,
    },
    /// Start direct chats.
    Chat {
        #[command(subcommand)]
        command: ChatCommand,
    },
    /// Inspect and manage sessions.
    Session {
        #[command(subcommand)]
        command: SessionCommand,
    },
    /// Post to or read a mission log.
    Msg {
        #[command(subcommand)]
        command: MsgCommand,
    },
    /// Emit a typed signal.
    Signal {
        /// Signal type from the Runner coordination protocol.
        r#type: String,
        /// JSON object carried by the signal.
        #[arg(long)]
        payload: Option<String>,
        /// Mission ID or unique prefix; required outside a mission; inside one, only the caller's own mission.
        #[arg(long)]
        mission: Option<String>,
        /// Attribute the signal to this roster handle.
        #[arg(long = "as")]
        from: Option<String>,
    },
    /// Ask the person at the app.
    Ask(AskArgs),
    /// Call any registered socket tool.
    Call {
        tool: String,
        arguments: Option<String>,
    },
    /// Print the command reference.
    Help { topic: Option<String> },
}

#[derive(Subcommand, Debug)]
pub(super) enum DaemonCommand {
    Status,
    Stop,
}

#[derive(Subcommand, Debug)]
pub(super) enum ProjectCommand {
    /// List projects.
    List,
    /// Show one project by ID or exact name.
    Show { project: String },
    /// Create a project.
    Create {
        name: String,
        /// Project directory; defaults to the current directory.
        #[arg(long)]
        path: Option<PathBuf>,
    },
    /// Rename a project.
    Rename { project: String, name: String },
    /// Delete a project and archive its members.
    Delete {
        project: String,
        /// Allow deletion when the project has running members.
        #[arg(long)]
        force: bool,
    },
}

#[derive(Subcommand, Debug)]
pub(super) enum WorktreeCommand {
    /// Create or reuse a linked git worktree under .worktrees/.
    Create {
        /// Branch name for the worktree.
        branch: String,
        /// Project ID or exact name whose directory holds the repository.
        #[arg(long, conflicts_with = "cwd")]
        project: Option<String>,
        /// Directory inside the repository; defaults to the current directory.
        #[arg(long, conflicts_with = "project")]
        cwd: Option<PathBuf>,
        /// Base ref for a new branch; defaults to origin/HEAD or the main checkout's HEAD.
        #[arg(long)]
        base: Option<String>,
    },
    /// List worktrees in the repository.
    List {
        /// Project ID or exact name whose repository to inspect.
        #[arg(long, conflicts_with = "cwd")]
        project: Option<String>,
        /// Directory inside the repository; defaults to the current directory.
        #[arg(long, conflicts_with = "project")]
        cwd: Option<PathBuf>,
    },
    /// Remove a linked git worktree under .worktrees/.
    Remove {
        /// Branch name or path of the worktree to remove.
        target: String,
        /// Project ID or exact name whose repository holds the worktree.
        #[arg(long, conflicts_with = "cwd")]
        project: Option<String>,
        /// Directory inside the repository; defaults to the current directory.
        #[arg(long, conflicts_with = "project")]
        cwd: Option<PathBuf>,
    },
}

#[derive(Args, Debug, Default)]
pub(super) struct RoleFields {
    /// Display name.
    #[arg(long)]
    pub(super) name: Option<String>,
    /// Agent runtime registry name.
    #[arg(long)]
    pub(super) runtime: Option<String>,
    /// Model override; pass an empty value to clear it.
    #[arg(long)]
    pub(super) model: Option<String>,
    /// Reasoning effort; pass an empty value to clear it.
    #[arg(long)]
    pub(super) effort: Option<String>,
    /// Codex Speed: inherit, standard, or fast.
    #[arg(long)]
    pub(super) speed: Option<SpeedArg>,
    /// Permission mode: default, accept_edits, auto, or bypass.
    #[arg(long)]
    pub(super) permission: Option<String>,
    /// Inline system prompt; pass an empty value to clear it.
    #[arg(long, conflicts_with = "prompt_file")]
    pub(super) prompt: Option<String>,
    /// Read the system prompt from a file, or - for stdin.
    #[arg(long, conflicts_with = "prompt")]
    pub(super) prompt_file: Option<PathBuf>,
    /// Set one KEY=VALUE environment entry; repeat as needed.
    #[arg(long = "env")]
    pub(super) env: Vec<String>,
    /// Working directory; pass an empty value to clear it.
    #[arg(long)]
    pub(super) cwd: Option<String>,
}

#[derive(Clone, Copy, Debug, ValueEnum)]
pub(super) enum SpeedArg {
    Inherit,
    Standard,
    Fast,
}

impl SpeedArg {
    pub(super) fn value(self) -> Value {
        match self {
            Self::Inherit => Value::Null,
            Self::Standard => json!("standard"),
            Self::Fast => json!("fast"),
        }
    }
}

#[derive(Subcommand, Debug)]
pub(super) enum RoleCommand {
    /// List reusable roles.
    List,
    /// Show a role by handle.
    Show { handle: String },
    /// Create a role.
    Create {
        handle: String,
        #[command(flatten)]
        fields: RoleFields,
    },
    /// Update a role.
    Update {
        handle: String,
        #[command(flatten)]
        fields: RoleFields,
    },
    /// Delete a role.
    Delete { handle: String },
    /// Create the bundled crew roles (shaper, coder-a/b, reviewer, …) that
    /// are missing, all with this runtime. Existing handles are left alone.
    SeedDefaults {
        /// Runtime for newly created roles (e.g. claude, codex).
        #[arg(long)]
        runtime: String,
    },
    /// Export a role to a `.role.toml` template.
    Export {
        role: String,
        /// Write the template atomically to this file instead of stdout.
        #[arg(short = 'o', long = "output")]
        output: Option<PathBuf>,
    },
    /// Import a standalone `.role.toml` template offline.
    Import {
        /// Path to a local `.role.toml` file, or `-` for stdin.
        file: PathBuf,
        /// Override the imported role handle.
        #[arg(long)]
        handle: Option<String>,
        /// Replace the template runtime; resets model, effort, and speed when changed.
        #[arg(long)]
        runtime: Option<String>,
        /// Print the import plan without creating anything.
        #[arg(long)]
        dry_run: bool,
    },
}

#[derive(Args, Debug, Default)]
pub(super) struct CrewCreateFields {
    /// Read crew conventions from a file, or - for stdin.
    #[arg(long)]
    pub(super) conventions_file: Option<PathBuf>,
}

#[derive(Args, Debug, Default)]
pub(super) struct CrewFields {
    /// New crew name.
    #[arg(long)]
    pub(super) name: Option<String>,
    /// Read crew conventions from a file, or - for stdin.
    #[arg(long)]
    pub(super) conventions_file: Option<PathBuf>,
}

#[derive(Subcommand, Debug)]
pub(super) enum CrewCommand {
    /// List crews.
    List,
    /// Show one crew and its slots.
    Show { crew: String },
    /// Create a crew.
    Create {
        name: String,
        #[command(flatten)]
        fields: CrewCreateFields,
    },
    /// Update a crew.
    Update {
        crew: String,
        #[command(flatten)]
        fields: CrewFields,
    },
    /// Delete a crew.
    Delete { crew: String },
    /// Add a role to a crew.
    Add {
        crew: String,
        role: String,
        /// Assign this in-crew handle.
        #[arg(long = "as")]
        handle: Option<String>,
        /// Override the role runtime for this slot.
        #[arg(long)]
        runtime: Option<String>,
        /// Override the role model for this slot.
        #[arg(long)]
        model: Option<String>,
        /// Override the role effort for this slot.
        #[arg(long)]
        effort: Option<String>,
        /// Codex Speed override: inherit, standard, or fast.
        #[arg(long)]
        speed: Option<SpeedArg>,
    },
    /// Update one crew slot by handle.
    Set {
        crew: String,
        handle: String,
        /// Rename the in-crew handle.
        #[arg(long = "as")]
        new_handle: Option<String>,
        /// Override the runtime; pass an empty value to inherit.
        #[arg(long)]
        runtime: Option<String>,
        /// Override the model; pass an empty value to inherit.
        #[arg(long)]
        model: Option<String>,
        /// Override the effort; pass an empty value to inherit.
        #[arg(long)]
        effort: Option<String>,
        /// Codex Speed override: inherit, standard, or fast.
        #[arg(long)]
        speed: Option<SpeedArg>,
    },
    /// Remove a slot from a crew.
    Remove { crew: String, handle: String },
    /// Reorder every crew slot by handle.
    Order {
        crew: String,
        #[arg(required = true, num_args = 1..)]
        handles: Vec<String>,
    },
    /// Export a crew and its referenced roles to a `.crew.toml` template.
    Export {
        crew: String,
        /// Write the template atomically to this file instead of stdout.
        #[arg(short = 'o', long = "output")]
        output: Option<PathBuf>,
    },
    /// Import a `.crew.toml` template offline, creating all roles fresh.
    Import {
        /// Path to a local `.crew.toml` file, or `-` for stdin.
        file: PathBuf,
        /// Override the imported crew name.
        #[arg(long)]
        name: Option<String>,
        /// Map a runtime (<from>=<to>); repeat as needed.
        #[arg(long = "map-runtime", value_name = "FROM=TO")]
        map_runtime: Vec<String>,
        /// Print the import plan without creating anything.
        #[arg(long)]
        dry_run: bool,
    },
}

#[derive(Subcommand, Debug)]
pub(super) enum MissionCommand {
    /// List active missions.
    List {
        /// Filter by crew ID or exact name.
        #[arg(long, conflicts_with = "linked_here")]
        crew: Option<String>,
        /// List the missions linked to this chat.
        #[arg(long)]
        linked_here: bool,
    },
    /// Show an operational mission snapshot.
    Show { mission: Option<String> },
    /// Verify a mission's event-log hash chain (tamper evidence).
    Verify { mission: Option<String> },
    /// Start a mission.
    Start {
        /// Crew ID or exact name.
        #[arg(long)]
        crew: Option<String>,
        /// Mission goal text.
        #[arg(long, conflicts_with = "goal_file")]
        goal: Option<String>,
        /// Read the mission goal from a file, or - for stdin.
        #[arg(long, conflicts_with = "goal")]
        goal_file: Option<PathBuf>,
        /// Mission title.
        #[arg(long)]
        title: String,
        /// Project ID or exact name whose directory the mission uses.
        #[arg(long, conflicts_with = "cwd")]
        project: Option<String>,
        /// Mission directory; defaults to the current directory.
        #[arg(long, conflicts_with = "project")]
        cwd: Option<PathBuf>,
        /// Create or reuse a linked git worktree for the mission.
        #[arg(long)]
        worktree: Option<String>,
        /// Base ref for a new worktree branch; requires --worktree.
        #[arg(long, requires = "worktree")]
        base: Option<String>,
        /// Link the mission to this chat without typing reports into it.
        #[arg(long)]
        no_report: bool,
    },
    /// Add a configured worker role to a running mission (person only).
    AddRole {
        mission: String,
        role: String,
        #[arg(long)]
        handle: Option<String>,
        #[arg(long)]
        runtime: Option<String>,
        #[arg(long)]
        model: Option<String>,
        #[arg(long)]
        effort: Option<String>,
        #[arg(long)]
        speed: Option<SpeedArg>,
        #[arg(long, conflicts_with = "task_file")]
        task: Option<String>,
        #[arg(long, conflicts_with = "task")]
        task_file: Option<PathBuf>,
    },
    /// Remove a worker from a running mission (person only).
    RemoveRole { mission: String, handle: String },
    /// Stop a running mission.
    Stop { mission: Option<String> },
    /// Resume every stopped session in a mission.
    Resume { mission: Option<String> },
    /// Archive a mission.
    Archive { mission: Option<String> },
    /// Restore an archived mission to active lists.
    Unarchive { mission: Option<String> },
    /// Rename a mission.
    Rename { mission: String, title: String },
    /// Pin a mission.
    Pin { mission: Option<String> },
    /// Unpin a mission.
    Unpin { mission: Option<String> },
    /// Move a mission into a project or unfile it.
    Move {
        mission: Option<String>,
        /// Destination project ID or exact name.
        #[arg(long, conflicts_with = "unfile")]
        project: Option<String>,
        /// Remove the mission from its project.
        #[arg(long, conflicts_with = "project")]
        unfile: bool,
    },
    /// Link a mission to a chat, which Runner then tells when it needs you, fails or settles.
    Link {
        mission: String,
        /// Direct chat session ID or unique prefix; defaults to this chat.
        #[arg(long)]
        chat: Option<String>,
        /// Link without typing reports into the chat.
        #[arg(long)]
        no_report: bool,
    },
    /// Remove a mission's link to its chat.
    Unlink { mission: String },
    /// Rate a finished mission up or down, or clear its rating (person only).
    Rate {
        mission: String,
        /// `up` or `down`; leave out with --clear.
        verdict: Option<String>,
        /// One line on what went well or badly. Never customer or service-user data.
        #[arg(long)]
        note: Option<String>,
        /// Remove the mission's rating.
        #[arg(long, conflicts_with_all = ["verdict", "note"])]
        clear: bool,
    },
    /// Show a mission's rating, its share of the plan allowance and what each slot used.
    Review {
        mission: Option<String>,
        /// Take a fresh allowance reading first (only while the mission is running).
        #[arg(long)]
        sample: bool,
    },
    /// Measure missions that already ran against the week that is still open (person only).
    UsageBackfill {
        /// How many days back to look (1 to 90).
        #[arg(long, default_value_t = 14)]
        days: u32,
    },
    /// List recent missions by the share of the weekly allowance they used.
    Usage {
        /// How many days back to look (1 to 90).
        #[arg(long, default_value_t = 7)]
        days: u32,
    },
    /// Record what each slot used, from JSON (person only).
    UsageRecord {
        mission: String,
        /// Read `{"slots": [...]}` (or a bare array of slots) from a file, or - for stdin.
        #[arg(long)]
        file: PathBuf,
    },
    /// Print a window from the mission event feed.
    Feed {
        mission: Option<String>,
        /// Follow pushed events until the mission ends or all its sessions exit.
        #[arg(long)]
        follow: bool,
        /// Start after this byte offset.
        #[arg(long)]
        since: Option<u64>,
        /// Maximum events to return.
        #[arg(long)]
        limit: Option<usize>,
        /// Ask the backend for chronological order.
        #[arg(long)]
        oldest_first: bool,
        /// Comma-separated signal kinds (or message) to include.
        #[arg(long, conflicts_with = "all")]
        types: Option<String>,
        /// Include only events from this handle.
        #[arg(long)]
        from: Option<String>,
        /// Include session_status and inbox_read noise.
        #[arg(long)]
        all: bool,
    },
    /// Answer a pending person question.
    Answer {
        mission: String,
        question_id: String,
        choice: String,
        /// A condition the choice does not carry, delivered with the answer.
        #[arg(long, conflicts_with = "note_file")]
        note: Option<String>,
        /// Read the note from a file, or from stdin with `-`.
        #[arg(long, conflicts_with = "note")]
        note_file: Option<PathBuf>,
    },
}

#[derive(Subcommand, Debug)]
pub(super) enum StandingCommand {
    /// List standing crews.
    List,
    /// Show a standing crew by ID or name.
    Show { standing: String },
    /// Create a standing crew.
    Create {
        name: String,
        /// Roster template: crew ID or exact name.
        #[arg(long)]
        crew: String,
        /// One specialty, e.g. "pipeline health".
        #[arg(long)]
        specialty: Option<String>,
        /// Goal text stamped onto spawned missions.
        #[arg(long, conflicts_with = "goal_file")]
        goal: Option<String>,
        /// Read the goal template from a file, or from stdin with `-`.
        #[arg(long, conflicts_with = "goal")]
        goal_file: Option<PathBuf>,
        /// Declared action limit; repeat as needed.
        #[arg(long = "limit")]
        limits: Vec<String>,
    },
    /// Update a standing crew by ID or name.
    Update {
        standing: String,
        /// Rename the standing crew.
        #[arg(long)]
        name: Option<String>,
        /// Point at a different roster crew (ID or exact name).
        #[arg(long)]
        crew: Option<String>,
        /// Replace the specialty text.
        #[arg(long)]
        specialty: Option<String>,
        /// Replace the goal template.
        #[arg(long, conflicts_with = "goal_file")]
        goal: Option<String>,
        /// Read the replacement goal template from a file, or `-` for stdin.
        #[arg(long, conflicts_with = "goal")]
        goal_file: Option<PathBuf>,
        /// Replace the action limits; repeat as needed.
        #[arg(long = "limit")]
        limits: Option<Vec<String>>,
        /// Hold spawning.
        #[arg(long, conflicts_with = "unpause")]
        pause: bool,
        /// Resume spawning.
        #[arg(long, conflicts_with = "pause")]
        unpause: bool,
    },
    /// Delete a standing crew by ID or name.
    Delete { standing: String },
    /// Spawn a mission from a standing crew by ID or name.
    Spawn { standing: String },
    /// Set (or replace) a standing crew's heartbeat schedule.
    Schedule {
        standing: String,
        /// Cron expression: `minute hour dom month dow` (UTC wall clock unless --timezone).
        #[arg(long)]
        cron: String,
        /// `UTC` or `local`.
        #[arg(long, default_value = "UTC")]
        timezone: String,
        /// Create the schedule held instead of active.
        #[arg(long)]
        hold: bool,
    },
    /// Remove a standing crew's heartbeat schedule.
    Unschedule { standing: String },
    /// Set (or replace) a standing crew's change watch: poll a shell
    /// command about once a minute and spawn a mission when it fires.
    Watch {
        standing: String,
        /// Shell command to poll.
        #[arg(long)]
        command: String,
        /// Watch directory; defaults to the daemon's working directory.
        #[arg(long)]
        cwd: Option<String>,
        /// `nonzero` fires on a nonzero exit; `match` fires when the
        /// trimmed output matches --pattern.
        #[arg(long, default_value = "nonzero")]
        trigger: String,
        /// Rust regex the trimmed output must match (needs --trigger match).
        #[arg(long)]
        pattern: Option<String>,
        /// Create the watch held instead of active.
        #[arg(long)]
        hold: bool,
    },
    /// Remove a standing crew's change watch.
    Unwatch { standing: String },
    /// Inspect or edit standing-crew memory.
    Memory {
        /// Use global memory instead of a crew's.
        #[arg(long, conflicts_with = "crew")]
        global: bool,
        /// Standing crew ID or exact name.
        #[arg(long, conflicts_with = "global")]
        crew: Option<String>,
        #[command(subcommand)]
        command: StandingMemoryCommand,
    },
    /// Export a standing crew to a portable TOML file.
    Export {
        standing: String,
        /// Write the file atomically to this path instead of stdout.
        #[arg(short = 'o', long = "output")]
        output: Option<PathBuf>,
    },
    /// Import a standing crew from a TOML file.
    Import {
        /// Path to a local TOML file, or `-` for stdin.
        file: PathBuf,
    },
}

#[derive(Subcommand, Debug)]
pub(super) enum StandingMemoryCommand {
    /// List memory entries (global entries first, then the crew's).
    List,
    /// Add a memory entry.
    Add {
        /// Text of the entry.
        text: String,
        /// Provenance: mission ID this was learned from.
        #[arg(long)]
        from_mission: Option<String>,
    },
    /// Forget a memory entry by ID.
    Forget { id: String },
    /// Replace a memory entry's text by ID (scope and provenance stay).
    Update { id: String, text: String },
    /// Harvest `LESSON?` lines from a mission's messages into a crew.
    Harvest {
        /// Mission to scan.
        #[arg(long)]
        mission: String,
        /// Standing crew ID or exact name to credit.
        #[arg(long)]
        crew: String,
    },
}

#[derive(Subcommand, Debug)]
pub(super) enum ChatCommand {
    /// Start a role-backed or runtime-only direct chat.
    Start {
        role: Option<String>,
        /// Start a role-free chat with this runtime.
        #[arg(long, conflicts_with = "role")]
        runtime: Option<String>,
        /// Model override.
        #[arg(long)]
        model: Option<String>,
        /// Reasoning effort override.
        #[arg(long)]
        effort: Option<String>,
        /// Codex Speed override: inherit, standard, or fast.
        #[arg(long)]
        speed: Option<SpeedArg>,
        /// Project ID or exact name whose directory the chat uses.
        #[arg(long, conflicts_with = "cwd")]
        project: Option<String>,
        /// Chat directory; defaults to the current directory.
        #[arg(long, conflicts_with = "project")]
        cwd: Option<PathBuf>,
        /// Create or reuse a linked git worktree for the chat.
        #[arg(long)]
        worktree: Option<String>,
        /// Base ref for a new worktree branch; requires --worktree.
        #[arg(long, requires = "worktree")]
        base: Option<String>,
    },
}

#[derive(Subcommand, Debug)]
pub(super) enum SessionCommand {
    /// List recent direct-chat sessions.
    List,
    /// Show one session with its live agent status.
    Show { session: String },
    /// Stop a session and leave it resumable.
    Stop { session: String },
    /// Stop and archive a direct chat.
    Archive {
        session: String,
        /// Stop and archive unarchived missions linked to this chat too.
        #[arg(long)]
        with_missions: bool,
    },
    /// Resume a stopped session.
    Resume { session: String },
    /// Restart a mission session with a fresh conversation.
    Restart { session: String },
}

#[derive(Subcommand, Debug)]
pub(super) enum MsgCommand {
    /// Post a mission message.
    Post {
        text: String,
        /// Address a roster handle; repeat for several recipients.
        #[arg(long)]
        to: Vec<String>,
        /// Mission ID or unique prefix; required outside a mission; inside one, only the caller's own mission.
        #[arg(long)]
        mission: Option<String>,
        /// Attribute the message to this roster handle.
        #[arg(long = "as")]
        from: Option<String>,
    },
    /// Read new inbox messages; --all shows crew history since joining.
    Read {
        /// Show all crew messages since joining.
        #[arg(long)]
        all: bool,
        /// Return messages after this event ID without marking them read.
        #[arg(long)]
        since: Option<String>,
        /// Filter by sender handle without marking messages read.
        #[arg(long)]
        from: Option<String>,
        /// Mission reference; only the caller's mission is supported.
        #[arg(long)]
        mission: Option<String>,
    },
}

#[derive(Args, Debug)]
pub(super) struct AskArgs {
    /// Ask the person at the app.
    pub(super) question: Option<String>,
    /// Ask the person at the app.
    #[arg(long, conflicts_with = "question")]
    pub(super) human: Option<String>,
    /// Comma-separated choices for the person.
    #[arg(long)]
    pub(super) choices: Option<String>,
    /// Mission ID or unique prefix; required outside a mission; inside one, only the caller's own mission.
    #[arg(long)]
    pub(super) mission: Option<String>,
    /// Attribute the question to this roster handle.
    #[arg(long = "as")]
    pub(super) from: Option<String>,
}
