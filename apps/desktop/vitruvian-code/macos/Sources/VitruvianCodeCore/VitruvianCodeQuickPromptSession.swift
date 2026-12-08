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
//
// Shared by the standalone Vitruvian Code app and the Code feature of the
// Vitruvian desktop app. Written for Vitruvian and released under MIT by its
// copyright holder on 2026-10-09 (apps/desktop/vitruvian-atrium/UPSTREAM.md).

import AppKit
import Foundation

/// One bubble in the Quick Prompt.
public struct VitruvianCodeChatMessage: Identifiable, Equatable {
    public enum Role: Equatable { case user, agent }

    public let id: UUID
    public let role: Role
    public var text: String
    public var isError: Bool
    public var durationMs: Int?
    public var inputTokens: Int?
    public var outputTokens: Int?
    public var cachedTokens: Int?
    public var numTurns: Int?
    public var toolCalls: Int?
    public var modelName: String?
    public var stopReason: String?
    public var toolSteps: [VitruvianCodeToolStep]?
    public var thinkingText: String?
    public var totalCostUSD: Double?
    public var approvalRequest: VitruvianCodeApprovalRequest?
    public var question: AgentQuestion?
    public var questionStatus: AgentQuestionStatus?
    /// How full the context window was after this reply's latest step.
    public var contextUsage: VitruvianCodeContextUsage?
    /// Reasoning tokens the model reported for this reply.
    public var thinkingTokens: Int?
    /// How long the model spent reasoning before it answered.
    public var thinkingDurationMs: Int?
    /// Live compaction item rendered as a compact timeline row.
    public var compaction: AgentLiveState.Compaction?
    /// When the message was written: now, for one the chat sends or
    /// receives; the record's own time, for one read back from a saved
    /// transcript that keeps one; nil when nothing says.
    public var createdAt: Date?

    public init(
        id: UUID = UUID(),
        role: Role,
        text: String,
        isError: Bool = false,
        durationMs: Int? = nil,
        inputTokens: Int? = nil,
        outputTokens: Int? = nil,
        cachedTokens: Int? = nil,
        numTurns: Int? = nil,
        toolCalls: Int? = nil,
        modelName: String? = nil,
        stopReason: String? = nil,
        toolSteps: [VitruvianCodeToolStep]? = nil,
        thinkingText: String? = nil,
        totalCostUSD: Double? = nil,
        approvalRequest: VitruvianCodeApprovalRequest? = nil,
        question: AgentQuestion? = nil,
        questionStatus: AgentQuestionStatus? = nil,
        contextUsage: VitruvianCodeContextUsage? = nil,
        thinkingTokens: Int? = nil,
        thinkingDurationMs: Int? = nil,
        compaction: AgentLiveState.Compaction? = nil,
        createdAt: Date? = nil
    ) {
        self.id = id
        self.role = role
        self.text = text
        self.isError = isError
        self.durationMs = durationMs
        self.inputTokens = inputTokens
        self.outputTokens = outputTokens
        self.cachedTokens = cachedTokens
        self.numTurns = numTurns
        self.toolCalls = toolCalls
        self.modelName = modelName
        self.stopReason = stopReason
        self.toolSteps = toolSteps
        self.thinkingText = thinkingText
        self.totalCostUSD = totalCostUSD
        self.approvalRequest = approvalRequest
        self.question = question
        self.questionStatus = questionStatus
        self.contextUsage = contextUsage
        self.thinkingTokens = thinkingTokens
        self.thinkingDurationMs = thinkingDurationMs
        self.compaction = compaction
        self.createdAt = createdAt
    }
}

/// A running agent turn, as the session can stop it and, for a turn that
/// reads its input as stream-json, write to it.
public struct VitruvianCodeRunningAgent {
    public var terminate: () -> Void
    /// Writes to the agent's standard input; nil when it has none open.
    public var sendInput: ((Data) -> Void)?
    /// Ends the agent's standard input. Claude Code reading stream-json
    /// waits for more until it ends, so the turn's end closes it.
    public var closeInput: (() -> Void)?

    public init(terminate: @escaping () -> Void,
                sendInput: ((Data) -> Void)? = nil,
                closeInput: (() -> Void)? = nil) {
        self.terminate = terminate
        self.sendInput = sendInput
        self.closeInput = closeInput
    }
}

/// The Quick Prompt's conversation: each turn runs `agy -p` with streamed
/// JSON and continues the conversation agy named on the first one, so the
/// agent keeps the context until New chat.
@MainActor
public final class VitruvianCodeQuickPromptSession: ObservableObject {
    @Published public var messages: [VitruvianCodeChatMessage] = []
    @Published public private(set) var isRunning = false
    /// True while at least one tool approval card in the conversation is awaiting a decision.
    @Published public private(set) var hasPendingApproval = false
    /// The chat's MCP status panel while it is open; nil when closed.
    @Published public private(set) var mcpStatusPanel: AgentMCPStatusPanel?
    /// The tool the agent is using right now, if any.
    @Published public private(set) var activity: String?
    @Published public private(set) var conversationID: String?
    @Published public var draft = "" {
        didSet { if draft != suggestionsHiddenFor { suggestionsHiddenFor = nil } }
    }
    /// The draft the `/` or `@` list was hidden for with Esc. It shows again
    /// as soon as the draft changes.
    @Published public private(set) var suggestionsHiddenFor: String?
    /// The drawer was opened only to give a `/` or `@` list room under the
    /// bare input, not by the user: hiding the list closes it too.
    public private(set) var sessionsHoldSuggestions = false
    /// Bumped when the prompt is shown, so the view puts the caret back.
    @Published public var focusSerial = 0
    /// True while the model's name is open for editing in the
    /// conversation's header. The view shows its editor exactly while this
    /// is true: it sets it on a click on the model's name, and clears it
    /// when the name is saved or the header goes. It is kept here, and not
    /// in the view, so that the window can ask what Esc means
    /// (`pressEscape`) and close the editor (`cancelInlineEditing`).
    @Published public var isEditingModel = false
    /// The drawer row whose name is open for editing (Rename…), if any. Kept
    /// here for the same reason as `isEditingModel`: Esc closes it first.
    @Published public var renamingSessionID: String?
    @Published public private(set) var mode: VitruvianCodeQuickPromptMode = .compact
    @Published public private(set) var sessions: [VitruvianCodeSessionSummary] = []
    /// True from the moment Clear All is asked for until its last delete
    /// is over. A second Clear All is not started meanwhile.
    @Published public private(set) var isClearingSessions = false
    @Published public var sessionFilter = ""
    /// The active session's title when resumed from the drawer.
    @Published public private(set) var sessionTitle: String?
    /// True while viewing or continuing a resumed conversation.
    @Published public private(set) var isResumed = false
    /// The last prompt that failed, allowing 1-click retry.
    @Published public var lastFailedPrompt: String?
    /// Elapsed seconds during current active generation.
    @Published public private(set) var elapsedSeconds: Int = 0
    /// History of sent prompts for Up/Down arrow navigation, oldest first.
    /// It starts as what the host kept, and each new prompt is handed back.
    @Published public var promptHistory: [String]
    @Published public var historyIndex: Int = -1
    /// Called when an agent turn completes, in place of telling the host
    /// directly: the engine sets it, to add whether its chat is on screen.
    var onTurnFinished: ((VitruvianCodeTurnNotice) -> Void)?
    /// Per-chat approval mode override; nil uses `configuration.approvalMode`.
    @Published public var chatApprovalMode: VitruvianCodeApprovalMode? = nil {
        didSet {
            guard !isApplyingChatModeState else { return }
            persistCurrentChatMode()
        }
    }
    /// Per-chat plan switch override; nil uses `host.planMode`.
    @Published public var chatPlanMode: Bool? = nil {
        didSet {
            guard !isApplyingChatModeState else { return }
            syncPlanModeFromEffective()
            persistCurrentChatMode()
        }
    }
    /// Turns run with `--mode plan` (read-only) while on. This is the plan
    /// switch the chat shows: setting it (the plan button, `/plan`) sets this
    /// chat's own override and never the host's plan mode, which only gives
    /// new chats their starting value.
    @Published public var planMode: Bool {
        didSet {
            guard !isSyncingPlanMode else { return }
            isApplyingChatModeState = true
            chatPlanMode = planMode
            isApplyingChatModeState = false
            persistCurrentChatMode()
        }
    }
    /// Turns run with `-w` (isolated git worktree) while on. Remembered.
    @Published public var worktreeMode: Bool {
        didSet { host.worktreeMode = worktreeMode }
    }
    /// The conversation's timeline sits on the left edge while on, on the
    /// right while off. Remembered.
    @Published public var timelineOnLeft: Bool {
        didSet { host.timelineOnLeft = timelineOnLeft }
    }
    /// How many prompts the host is given to keep. The running chat holds
    /// every prompt sent since it opened; only what is saved is cut.
    public static let savedPromptHistoryLimit = 20

    public enum TranscriptFollowerMode: Equatable, Sendable {
        case full
        case subagentsOnly
    }

    /// Maximum consecutive restart failures before refusing auto-restarts until a new chat or connection change.
    public static let maxConsecutiveRestartFailures = 3

    /// Idle shutdown limit before tearing down an unused persistent connection
    /// (`ProviderSessionManager.ts:61`: `DEFAULT_IDLE_TIMEOUT_MS = 30 * 60 * 1000`). Injectable for tests.
    public var idleConnectionTimeout: TimeInterval = AntigravityACPSupport.defaultIdleTimeout
    /// How many more timeouts the idle stop waits for a subagent still at work before it stops
    /// the agent anyway: a subagent the app never hears finish must not keep it up for good.
    public var maxIdleStopDeferrals = 3
    private var idleStopDeferrals = 0

    @Published public private(set) var activeSubagents: [VitruvianCodeActiveSubagent] = []
    @Published public var isFollowerActive: Bool = false
    public private(set) var transcriptFollowerMode: TranscriptFollowerMode = .full
    public private(set) var consecutiveRestartFailures = 0
    public private(set) var isConnectionLockedAfterFailures = false
    public internal(set) weak var engine: VitruvianCodeEngine?
    private var followerTimer: Timer?
    private var lastTranscriptModDate: Date?
    private var lastTranscriptSize: UInt64?
    private var activeProvider: VitruvianCodeCLIProvider?

    private let environment: VitruvianCodeEngine.Environment
    /// The app's settings, text and notices. Asked each time, never kept.
    private let host: any VitruvianCodeHost

    private var connection: (any AgentConnection)?
    private var liveConnection: (any PersistentAgentConnection)?
    private var liveConnectionProviderID: UUID?
    private var liveConnectionKind: AgentConnectionKind?
    /// The model an Ollama (claude) live connection was started with: Ollama's model is set
    /// when the helper starts (`OllamaClaude`), so a chat that switches model gets a new
    /// connection, which resumes the same conversation. Nil for every other connection.
    private var liveConnectionOllamaModel: String?
    private var liveConnectionWorktree: Bool?
    /// The folder the live connection was started in. A connection runs where
    /// it started, so one started for another folder is not reused.
    private var liveConnectionDirectory: String?
    /// The folder the last live connection of this chat was started in. Unlike
    /// the live fields it survives an idle shutdown, so a chat that was moved
    /// to another folder while idle still starts fresh there.
    private var lastLaunchDirectory: String?
    /// The folder a reopened conversation ran in, with the folder setting at
    /// the time it was reopened. A conversation belongs to its folder, as a
    /// T3 Code thread belongs to its project, so it goes on running there
    /// until the person picks another folder (the setting changes).
    private var resumedDirectory: (path: String, configured: String)?
    private var liveEventDrainTask: Task<Void, Never>?
    private var idleShutdownTask: Task<Void, Never>?
    private var pendingConnectionStops: [UUID: Task<Void, Never>] = [:]
    public private(set) var liveWorktreePath: String?
    private var awaitingWorktree = false
    private var lastTurnProviderID: UUID?
    /// One app turn, for the context a chat hands another agent (T3 Code's runs): which agent
    /// it went to, the user message that started it, the session it ran in, and whether the
    /// agent answered it. A turn whose session started but whose prompt never got an answer is
    /// not counted as seen, so context it carried is still owed.
    private struct HandoffRun {
        let ordinal: Int
        let providerID: UUID
        let userMessageID: UUID?
        var sessionID: String?
        var carriedContext = false
        var reachedAgent = false
        var seen: Bool { sessionID != nil && reachedAgent }
    }
    private var handoffRuns: [HandoffRun] = []
    /// Context owed to an agent the chat switched to, kept until a turn carrying it reaches the
    /// agent (T3 Code keeps an unsent handoff for the next turn).
    private struct PendingHandoff {
        let providerID: UUID
        var strategy: AgentContextHandoff.Strategy
        /// For `deltaSinceTargetLastSeen`, the agent's last answered turn.
        var sinceOrdinal: Int
    }
    private var pendingHandoff: PendingHandoff?
    /// Sessions the chat may resume: ones a turn reached, the agent reopened, or the chat was
    /// opened from. A session whose first turn failed is kept as the chat's ID but not resumed,
    /// since the agent may never have saved it (T3 Code's `ClaudeAdapterV2.ts`: "retries must not
    /// resume sessions that failed to create").
    private var resumableSessionIDs: Set<String> = []
    /// The chat's thread name in a handoff: the first session the chat had.
    private var handoffThreadID: String?
    /// Rows the app put in the chat, which are not part of the conversation: its notices, and a
    /// reopened chat's preview line when its transcript could not be read.
    private var handoffNoticeIDs: Set<UUID> = []
    private var lastTurnConnectionKind: AgentConnectionKind?
    private var lastTurnWasPersistent = false
    private var lastRestartFailureMessage: String?
    private var hasReceivedTurnFinishedEvent = false
    private var turnFinishedWaiters: [CheckedContinuation<Void, Never>] = []
    private var isApplyingChatModeState = false
    private var isSyncingPlanMode = false
    private var replyID: UUID?
    /// When this turn's first thought arrived, for the "Thought for" timer.
    private var thinkingStartedAt: Date?
    /// Structured live session state from non-message `AgentEvent` updates.
    @Published public private(set) var liveState = AgentLiveState()
    /// Per-chat connection override (e.g. `.commandLine` chosen from the error card),
    /// persisted by conversation ID in `host.chatConnections` and cleared on New Chat.
    @Published public private(set) var chatConnectionOverride: AgentConnectionKind? = nil
    /// True after the user clicks Keep on the idle compaction chip until the next compaction.
    @Published public private(set) var compactionChipDismissed: Bool = false
    /// Most recent live-connection failure for the error card (nil for command-line chats).
    @Published public private(set) var lastLiveFailure: AgentLiveFailure? = nil
    /// The terminal sign-in the sheet shows, while it is open (`ACPAuth`).
    @Published public private(set) var signInRun: ACPSignInRun? = nil
    /// Starts sign-in programs; tests replace it with fakes.
    public var signInLauncher: ACPSignInLauncher = ACPAuth.liveLauncher
    /// An agent sign-in method to send as `authenticate` on the next connection.
    private var pendingSignInMethodID: String? = nil
    private var turnStartedPrompt = false
    /// The files and picked mentions that went with the last turn, kept so that a
    /// Retry, a Resume or "Use command line" sends them again with the failed prompt.
    private var lastTurnAttachments: [VitruvianCodeAttachment] = []
    private var lastTurnPickedMentions: [String] = []
    private var turnReceivedUsageLimit = false
    private var turnFailure: AgentFailure? = nil
    /// Inline error shown on the live settings bar when updating a config option fails.
    @Published public private(set) var liveConfigOptionError: String?
    /// True while a `setLiveConfigOption` call is awaiting agent confirmation.
    @Published public private(set) var isUpdatingLiveConfigOption = false
    /// Slash commands the CLI last reported; merged with the built-ins.
    @Published public private(set) var cliSlashCommands: [String] = []
    /// Slash commands with descriptions and hints reported over ACP; takes precedence when non-empty.
    @Published public private(set) var agentSlashCommands: [VitruvianCodeSlashCommand] = []
    /// Every `/` command the composer offers.
    public var slashCommands: [VitruvianCodeSlashCommand] {
        if !agentSlashCommands.isEmpty {
            return VitruvianCodeSlashCommand.merged(commands: agentSlashCommands)
        }
        return VitruvianCodeSlashCommand.merged(cli: cliSlashCommands)
    }
    /// The agent's own settings for the row under the composer. They are
    /// the open session's, so they are shown only while that session's agent
    /// is `provider`, the one picked. After a switch to another agent the row
    /// is empty until that agent's first turn brings its own.
    public func agentSettings(for provider: VitruvianCodeCLIProvider) -> [AgentConfigOption] {
        if let sessionProvider = lastTurnProviderID, sessionProvider != provider.id { return [] }
        return liveState.configOptions
    }

    /// Whether `prompt` is one of the agent's own `/` commands (one the
    /// agent reported, not a built-in the app runs itself), with or without
    /// an argument.
    func isAgentCommand(_ prompt: String) -> Bool {
        let trimmed = prompt.trimmingCharacters(in: .whitespacesAndNewlines)
        guard trimmed.hasPrefix("/") else { return false }
        let name = trimmed.dropFirst().split(maxSplits: 1, whereSeparator: \.isWhitespace).first.map(String.init) ?? ""
        guard !name.isEmpty, !name.contains("/") else { return false }
        let reported = Set(agentSlashCommands.map(\.name) + cliSlashCommands.map {
            $0.hasPrefix("/") ? String($0.dropFirst()) : $0
        })
        return reported.contains(name.lowercased()) || reported.contains(name)
    }

    /// The commands that match the draft, empty unless it is a lone `/word`.
    public var matchingSlashCommands: [VitruvianCodeSlashCommand] {
        if draft == suggestionsHiddenFor { return [] }
        return VitruvianCodeSlashCommand.matching(draft, in: slashCommands)
    }
    /// Workspace paths explicitly chosen from the `@` popover for the current draft.
    private var pickedMentions: [String] = []
    /// This chat's successful non-mode `setLiveConfigOption` choices (id to value). A new
    /// connection starts on the agent's defaults, so these are re-applied before its first prompt.
    private var rememberedConfigChoices: [String: AgentConfigValue] = [:]
    /// Counts `config_options` events handled, so a new connection's first list can be awaited.
    private var configOptionsEventCount = 0
    /// Files and screenshots that go with the next turn. They are handed to
    /// the agent when the turn starts, and the list is empty again then.
    @Published public var attachments: [VitruvianCodeAttachment] = []
    /// The next turn continues a copy of the open conversation instead of
    /// the conversation itself (Claude's `--fork-session`). Set by Fork,
    /// cleared when that turn starts.
    @Published public var forkNextTurn = false
    /// A prompt sent while a turn was still running. It goes as the next
    /// turn once this one ends cleanly; a turn that is stopped or fails
    /// leaves it here, on show, for the user to send or drop. A second
    /// prompt queued meanwhile is added below the first, after a blank
    /// line, so nothing typed is lost (`queue`).
    @Published public var queuedPrompt: String?
    /// The working tree as it was before the last turn, when the chat runs
    /// in a git repository (`VitruvianCodeSupport.gitCheckpoint`), and the
    /// folder it was taken in. Undo Turn puts the files back from it.
    @Published public private(set) var undoCheckpoint: String?
    private var undoCheckpointDirectory: String?
    /// Takes the working tree's checkpoint before a turn, and puts it back
    /// on Undo Turn. The live ones run git; a test can put its own here.
    public var takeCheckpoint: (String) -> String? = { directory in
        guard VitruvianCodeSupport.isGitRepo(at: URL(fileURLWithPath: directory)) else { return nil }
        return VitruvianCodeSupport.gitCheckpoint(in: directory)
    }
    public var restoreCheckpoint: (String, String) -> Bool = { checkpoint, directory in
        VitruvianCodeSupport.restoreGitCheckpoint(checkpoint, in: directory)
    }
    /// The settings and program the last turn ran with: a queued prompt
    /// goes with the same ones.
    private var lastTurnConfiguration: VitruvianCodeConfiguration?
    private var lastTurnAgentPath: String?
    /// The drawer's sessions as the provider listed them, before the
    /// user's pins and names (`sessionPreferences`) are applied.
    private var listedSessions: [VitruvianCodeSessionSummary] = []
    /// The list the drawer wants now: which agent and folder, and the
    /// transcript rows shown for it. An agent's answer is shown only when it
    /// is for this, so one that comes back after a switch of agent or folder
    /// is dropped.
    private var sessionHistoryWanted: (key: String, directory: String, transcriptRows: [VitruvianCodeSessionSummary])?
    /// The agent and folder a `session/list` request is out for. One at a
    /// time: a refresh while it runs sends nothing more and takes its answer.
    private var sessionHistoryInFlight: String?
    /// Agents (provider and program) that said they have no `session/list`:
    /// not asked again until the app restarts.
    private var sessionListUnsupported: Set<String> = []
    /// Pins and renamed titles of the drawer's sessions. The host keeps
    /// them; they are read each time, never kept here.
    public var sessionPreferences: VitruvianCodeSessionPreferences { host.sessionPreferences }
    /// The working folder's files for `@` mentions, read once per folder.
    @Published public private(set) var workspaceFiles: [String] = []
    private var workspaceFilesDirectory: String?
    private var workspaceFilesCache: [String: [String]] = [:]
    private var currentToolCalls = 0
    /// Tools the user allowed for the rest of the conversation: a later
    /// request for one is answered yes without asking again. Cleared by
    /// New chat and by resuming another conversation.
    public private(set) var sessionAllowedTools: Set<String> = []
    /// The `request_id`s this turn's agent is waiting on an answer to. An
    /// approval card from an earlier turn answers nothing.
    var awaitingAnswers: Set<String> = []
    /// True once the turn's result has come and its input is closed.
    private var turnInputClosed = false
    /// True once a step of this turn has said how much context it used.
    private var turnReportedContext = false
    private var elapsedTimer: Timer?
    /// Callbacks from a turn that has since been stopped or replaced are dropped.
    private var turn = 0
    private var stoppedByUser = false
    /// True from the moment a turn asks Ollama which models it has until
    /// the agent is started with the answer, or the turn is stopped.
    private var awaitingModel = false
    private var reportedError = false
    /// What the agent said went wrong this turn, as its error bubble shows
    /// it; the last one, if it said so more than once.
    private var reportedErrorText: String?
    /// Output that is not stream JSON (agy's own errors), kept for a failure.
    private var noise: [String] = []

    // MARK: - Orca ADE Capabilities (Waves A, B, C)

    /// Active ADE modal/drawer panel displayed inside the Quick Prompt chat view.
    @Published public var activeADEPanel: VitruvianCodeADEPanel?
    /// Initial URL opened when `/design` or the Design Mode panel is launched.
    @Published public var designModeInitialURL: String = "http://localhost:3000"
    /// Engine-managed git worktrees (`~/.vitruvian-code/worktrees/<repo>/<branch>`).
    public let worktreeManager = VitruvianCodeWorktreeManager()
    /// Multi-agent side-by-side race coordinator.
    public lazy var raceSession = VitruvianCodeRaceSession(worktreeManager: worktreeManager)
    /// Per-turn git checkpoint timeline & AI vs human attribution.
    public let checkpointTimeline = VitruvianCodeCheckpointTimeline()
    /// Interactive diff review session with line-level annotations.
    public let diffReviewSession = VitruvianCodeDiffReviewSession()
    private var diffReviewGeneration: UInt64 = 0
    private var diffReviewTask: Task<Void, Never>?
    internal var diffReviewFilesBuilder: @Sendable ([VitruvianCodeToolStep.Diff], String?) -> [VitruvianCodeDiffFile] = { diffs, workdir in
        VitruvianCodeDiffParser.buildDiffFiles(from: diffs, workingDirectory: workdir)
    }
    /// Unified Agent Inbox & Fleet Telemetry center.
    public let inboxCenter = VitruvianCodeInboxCenter()
    /// Multi-account credential profile switcher & 5h/7d usage tracker.
    public let accountManager: VitruvianCodeAccountManager
    /// Scheduled cron/interval automation manager.
    public let automationManager: VitruvianCodeAutomationManager
    /// Multi-task orchestration run coordinator & JSON-RPC control server.
    public let orchestrationCoordinator: VitruvianCodeOrchestrationCoordinator
    /// Per-worktree `PLAN.md` scratchpad store.
    public let workspaceNoteStore: VitruvianCodeWorkspaceNoteStore
    /// GitHub PRs, GitHub Issues, and Linear tasks loaded for the workspace.
    @Published public var taskItems: [VitruvianCodeTaskItem] = []
    /// Configured SSH remote worktree hosts.
    @Published public var remoteHosts: [VitruvianCodeRemoteHost] = []

    public init(environment: VitruvianCodeEngine.Environment, host: any VitruvianCodeHost) {
        self.environment = environment
        self.host = host
        self.planMode = host.planMode
        self.worktreeMode = host.worktreeMode
        self.timelineOnLeft = host.timelineOnLeft
        self.promptHistory = host.promptHistory
        let paths = VitruvianCodeSupport.statePaths(
            configuredBotDirectory: host.configuredBotDirectory,
            home: environment.home,
            defaultStateDirectory: environment.stateDirectory,
            stateDirectoryOverride: environment.stateDirectoryOverride
        )
        self.accountManager = VitruvianCodeAccountManager(
            stateDirectory: paths.stateDirectory,
            readFile: environment.readFile,
            writePrivateFile: environment.writePrivateFile
        )
        self.automationManager = VitruvianCodeAutomationManager(
            stateDirectory: URL(fileURLWithPath: paths.stateDirectory)
        )
        self.orchestrationCoordinator = VitruvianCodeOrchestrationCoordinator(
            worktreeRoot: paths.worktreesDirectory
        )
        self.workspaceNoteStore = VitruvianCodeWorkspaceNoteStore(
            worktreePath: environment.home,
            readFile: environment.readFile,
            writeFile: environment.writePrivateFile
        )
    }

    /// Send is offered only for a prompt with text and no turn in flight.
    public var canSend: Bool {
        !isRunning && !draft.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
    }

    public var filteredSessions: [VitruvianCodeSessionSummary] {
        VitruvianCodeSessionSummary.filter(sessions, by: sessionFilter)
    }

    /// Opens the drawer with a fresh list from the active provider, or closes it again.
    public func toggleSessions(configuration: VitruvianCodeConfiguration) {
        if mode == .sessions {
            closeSessions()
            return
        }
        sessionFilter = ""
        refreshSessions(configuration: configuration)
        mode = .sessions
        sessionsHoldSuggestions = false
    }

    /// Opens the drawer to give a `/` or `@` list room under the bare input.
    public func openSessionsForSuggestions(configuration: VitruvianCodeConfiguration) {
        guard mode == .compact else { return }
        toggleSessions(configuration: configuration)
        sessionsHoldSuggestions = true
    }

    /// Closes the drawer, back to the conversation (or the bare input when there is none).
    public func closeSessions() {
        guard mode == .sessions else { return }
        mode = messages.isEmpty ? .compact : .chat
        sessionsHoldSuggestions = false
    }

    /// Refreshes the session list using the active provider, with the
    /// user's pins and names applied (pinned ones first).
    ///
    /// The transcript readers' list shows at once, as before. When this chat
    /// has a live connection to the same agent and it advertises
    /// `session/list`, the agent is also asked over it, and its own list
    /// (titles, times, folders) replaces that one when it answers
    /// (`AgentSessionHistory`). No agent process is ever started for this:
    /// with no live connection the transcript list is the list. If the agent
    /// does not offer the list, or the request fails, the transcript list stays.
    public func refreshSessions(configuration: VitruvianCodeConfiguration) {
        let directory = sessionsDirectory(for: configuration)
        let transcriptRows = environment.listSessions(directory, configuration.activeProvider,
                                                      host.hiddenClaudeSessionIDs)
        listedSessions = transcriptRows
        sessions = sessionPreferences.apply(to: listedSessions)
        refreshSessionsFromAgent(configuration: configuration, directory: directory, transcriptRows: transcriptRows)
    }

    /// Asks the chat's open connection for the agent's own session list, when it
    /// is the same agent and offers `session/list`. One request at a time.
    private func refreshSessionsFromAgent(configuration: VitruvianCodeConfiguration, directory: String,
                                          transcriptRows: [VitruvianCodeSessionSummary]) {
        let provider = configuration.activeProvider
        let agentKey = provider.id.uuidString + "|" + (engine?.agentPath ?? lastTurnAgentPath ?? "")
        let key = agentKey + "|" + directory
        sessionHistoryWanted = (key, directory, transcriptRows)
        guard !sessionListUnsupported.contains(agentKey), sessionHistoryInFlight == nil,
              let live = liveConnection, live.isConnected, liveConnectionProviderID == provider.id,
              live.capabilities.listSessions, let lister = live as? any AgentSessionListing else { return }

        sessionHistoryInFlight = key
        Task { @MainActor [weak self] in
            let outcome: Result<[AgentListedSession], any Error>
            do {
                outcome = .success(try await AgentSessionHistory.fetchAll(
                    from: lister, cwd: directory.isEmpty ? nil : directory))
            } catch {
                outcome = .failure(error)
            }
            guard let self else { return }
            self.sessionHistoryInFlight = nil
            switch outcome {
            case .success(let listed):
                guard let wanted = self.sessionHistoryWanted, wanted.key == key else { return }
                self.showAgentSessions(listed, directory: wanted.directory, transcriptRows: wanted.transcriptRows)
            case .failure(let error):
                // Not offered: not asked again. Anything else (signed out, the
                // connection closing): today's list stays, without a message.
                if case ACPConnectionError.sessionListNotAdvertised = error {
                    self.sessionListUnsupported.insert(agentKey)
                }
            }
        }
    }

    private func showAgentSessions(_ listed: [AgentListedSession], directory: String,
                                   transcriptRows: [VitruvianCodeSessionSummary]) {
        listedSessions = AgentSessionHistory.summaries(
            listed: listed, directory: directory, home: environment.home, transcriptRows: transcriptRows)
        sessions = sessionPreferences.apply(to: listedSessions)
    }

    /// Applies the agent's `session_info_update` for the open conversation to its
    /// row in the list, so a new title or time shows without a refresh.
    private func applySessionInfoToList(title: String?, updatedAt: String?) {
        guard let id = conversationID, !id.isEmpty else { return }
        let updated = AgentSessionHistory.applyingSessionInfo(
            title: title, updatedAt: updatedAt, sessionID: id, to: listedSessions)
        guard updated != listedSessions else { return }
        listedSessions = updated
        sessions = sessionPreferences.apply(to: listedSessions)
    }

    // MARK: - Pins, names and forks

    /// Pins a session to the top of the drawer, or lets it go back to its
    /// place by date. Remembered across launches.
    public func togglePin(_ summary: VitruvianCodeSessionSummary) {
        var preferences = host.sessionPreferences
        preferences.togglePin(summary.id)
        host.sessionPreferences = preferences
        sessions = sessionPreferences.apply(to: listedSessions)
    }

    /// Gives a session a name of the user's own in the drawer; an empty
    /// name gives it back the one the provider recorded. The provider's
    /// own files are not touched.
    public func rename(_ summary: VitruvianCodeSessionSummary, to title: String) {
        renamingSessionID = nil
        var preferences = host.sessionPreferences
        preferences.rename(id: summary.id, to: title.trimmingCharacters(in: .whitespacesAndNewlines))
        host.sessionPreferences = preferences
        sessions = sessionPreferences.apply(to: listedSessions)
        if conversationID == summary.id {
            let renamed = sessions.first(where: { $0.id == summary.id })?.title ?? ""
            if !renamed.isEmpty { sessionTitle = renamed }
        }
    }

    /// Opens a past session so that the next turn continues a copy of it:
    /// the original is left as it was.
    public func fork(_ summary: VitruvianCodeSessionSummary, configuration: VitruvianCodeConfiguration) {
        resume(summary, configuration: configuration)
        forkNextTurn = true
    }

    /// The open conversation's next turn goes to a copy of it. False, and
    /// nothing changed, when there is no conversation yet to copy.
    @discardableResult
    public func forkCurrentConversation() -> Bool {
        guard let conversationID, !conversationID.isEmpty else { return false }
        forkNextTurn = true
        return true
    }

    /// Archives a session and reloads the drawer list. A session with no
    /// engine does the engine's work itself, with its own home and host.
    public func archive(_ summary: VitruvianCodeSessionSummary, configuration: VitruvianCodeConfiguration) {
        if let engine {
            engine.archiveSession(summary, configuration: configuration)
        } else {
            VitruvianCodeEngine.archiveSession(home: environment.home, id: summary.id,
                                            provider: configuration.activeProvider, host: host)
        }
        refreshSessions(configuration: configuration)
    }

    /// Unarchives a session and reloads the drawer list.
    public func unarchive(_ summary: VitruvianCodeSessionSummary, configuration: VitruvianCodeConfiguration) {
        if let engine {
            engine.unarchiveSession(summary, configuration: configuration)
        } else {
            VitruvianCodeEngine.unarchiveSession(home: environment.home, id: summary.id,
                                              provider: configuration.activeProvider, host: host)
        }
        refreshSessions(configuration: configuration)
    }

    /// Deletes an agy conversation for good and reloads the drawer list.
    /// Returns false, having changed nothing, for any other provider's.
    /// If it was the conversation open in the chat, the chat is new: the
    /// next prompt would otherwise try to resume one that is gone.
    @discardableResult
    public func delete(_ summary: VitruvianCodeSessionSummary, configuration: VitruvianCodeConfiguration) -> Bool {
        let deleted = VitruvianCodeEngine.deleteSession(id: summary.id, provider: configuration.activeProvider,
                                                     environment: environment)
        if deleted, conversationID == summary.id { newChat() }
        if deleted { sweepStorage(configuration: configuration) }
        refreshSessions(configuration: configuration)
        return deleted
    }

    /// The last storage sweep started, for a caller (a test) that wants to
    /// wait for it.
    public private(set) var storageSweep: Task<VitruvianCodeStorageSweep.Report, Never>?

    /// Starts a sweep that finishes any delete cut short, from the
    /// pending-deletes record, off the main thread (`VitruvianCodeStorageSweep`).
    /// Files no recorded delete covers are only reported. Run at launch and
    /// after each delete, as T3 Code runs its `StorageCleanup.sweep`.
    ///
    /// Nil, and nothing done, for an environment with no off-main SQLite
    /// (`runSqliteOffMain`): only a test double leaves that out, and a sweep
    /// must never wait on the main thread.
    @discardableResult
    public func sweepStorage(configuration: VitruvianCodeConfiguration) -> Task<VitruvianCodeStorageSweep.Report, Never>? {
        guard let sqlite = environment.runSqliteOffMain else { return nil }
        let home = environment.home
        let stateDirectory = environment.stateDirectory
        let live = liveWorktreePath.map { [$0] } ?? []
        let configured = configuration.workingDirectory.trimmingCharacters(in: .whitespaces)
        let repositories = configured.isEmpty
            ? []
            : [VitruvianCodeSupport.botDirectory(configured: configured, home: home)]
        let task = Task.detached(priority: .utility) {
            await VitruvianCodeStorageSweep.run(home: home, stateDirectory: stateDirectory, liveWorktrees: live,
                                                repositories: repositories, sqlite: sqlite)
        }
        storageSweep = task
        return task
    }

    /// Deletes every agy conversation of the working folder, as the
    /// standalone app's "Clear All" does, and reloads the drawer list.
    ///
    /// The folder is the one the settings name, or home when they name
    /// none. It is used as named even if it is gone, and never widened:
    /// the drawer lists every folder's conversations when none is set,
    /// but "all" here is always one folder's.
    ///
    /// It comes back at once, before anything is deleted. The deleting is
    /// up to 200 runs of `sqlite3`, each of which can wait two seconds on
    /// an index agy has locked, so none of it is waited for on the main
    /// thread: `isClearingSessions` is true until it is over, and the list
    /// is read again then. The task it returns ends at that moment with
    /// how many went, for a caller that wants to know. Asked again while
    /// one clear is under way, it does nothing and its task gives 0.
    @discardableResult
    public func deleteAll(in configuration: VitruvianCodeConfiguration) -> Task<Int, Never> {
        guard !isClearingSessions else { return Task { 0 } }
        isClearingSessions = true
        let configured = configuration.workingDirectory.trimmingCharacters(in: .whitespaces)
        let directory = configured.isEmpty
            ? environment.home
            : VitruvianCodeSupport.botDirectory(configured: configured, home: environment.home)
        return Task { [weak self] in
            guard let environment = self?.environment else { return 0 }
            let deleted = await VitruvianCodeEngine.deletedSessionIDsOffMain(
                directory: directory, provider: configuration.activeProvider, environment: environment)
            guard let self else { return deleted.count }
            self.isClearingSessions = false
            // As for one conversation: the open chat is new if it went too.
            if let open = self.conversationID, deleted.contains(open) { self.newChat() }
            if !deleted.isEmpty { self.sweepStorage(configuration: configuration) }
            self.refreshSessions(configuration: configuration)
            return deleted.count
        }
    }

    /// Starts watching the transcript file for live updates while in chat mode.
    public func startTranscriptFollower(
        provider: VitruvianCodeCLIProvider? = nil,
        mode: TranscriptFollowerMode? = nil
    ) {
        if let provider { self.activeProvider = provider }
        let effectiveProvider = provider ?? activeProvider ?? engine?.configuration.activeProvider ?? .antigravity
        // Claude on the Agent SDK sends everything as events, so its transcript is not followed:
        // following it too would show each message twice (docs/designs/vitruvian-code-acp.md,
        // "Transcript follower in live chats").
        if effectiveProvider.runsOnClaudeSDK {
            stopTranscriptFollower()
            return
        }
        transcriptFollowerMode = mode ?? (
            (effectiveProvider.route == .antigravity && effectiveProvider.connection == .acp)
                ? .subagentsOnly
                : .full
        )
        guard let convID = conversationID, !convID.isEmpty, modeOrChatIsActive else { return }
        stopTranscriptFollower()
        isFollowerActive = true
        if !messages.isEmpty {
            recordCurrentTranscriptState()
        }
        // Read at once: the file may not change again while it is open.
        refreshActiveSubagents()
        checkTranscriptUpdates()
        followerTimer = Timer.scheduledTimer(withTimeInterval: 1.5, repeats: true) { [weak self] _ in
            MainActor.assumeIsolated {
                self?.checkTranscriptUpdates()
            }
        }
    }

    /// The subagents the open conversation's transcript says are at work.
    private func refreshActiveSubagents() {
        guard let convID = conversationID, !convID.isEmpty else { return }
        let provider = activeProvider ?? .antigravity
        let parsed = environment.readTranscriptRaw(convID, provider)
            .map(VitruvianCodeEngine.parseActiveSubagents(from:)) ?? []
        if activeSubagents != parsed { activeSubagents = parsed }
    }

    /// Stops watching the transcript file.
    public func stopTranscriptFollower() {
        followerTimer?.invalidate()
        followerTimer = nil
        isFollowerActive = false
        lastTranscriptModDate = nil
        lastTranscriptSize = nil
    }

    private func recordCurrentTranscriptState() {
        guard let convID = conversationID, !convID.isEmpty else { return }
        let provider = activeProvider ?? engine?.configuration.activeProvider ?? .antigravity
        guard let path = environment.transcriptPath(convID, provider),
              let attrs = try? FileManager.default.attributesOfItem(atPath: path) else { return }
        lastTranscriptModDate = attrs[.modificationDate] as? Date
        lastTranscriptSize = (attrs[.size] as? NSNumber)?.uint64Value
    }

    /// Merges transcript messages from disk with the in-memory messages so
    /// live turn metrics (cost, tokens, duration, thinking time, approvals)
    /// are never wiped by a transcript reload.
    public nonisolated static func mergingTranscriptReload(existing: [VitruvianCodeChatMessage],
                                                           reloaded: [VitruvianCodeChatMessage]) -> [VitruvianCodeChatMessage] {
        guard !existing.isEmpty else { return reloaded }
        guard reloaded.count > existing.count else { return existing }
        var merged = existing
        for idx in existing.count..<reloaded.count {
            merged.append(reloaded[idx])
        }
        return merged
    }

    /// Checks the transcript file for updates and refreshes messages and active subagents.
    public func checkTranscriptUpdates() {
        guard let convID = conversationID, !convID.isEmpty else { return }
        let provider = activeProvider ?? .antigravity
        guard let path = environment.transcriptPath(convID, provider) else { return }

        let fm = FileManager.default
        var isChanged = false
        if let attrs = try? fm.attributesOfItem(atPath: path) {
            let modDate = attrs[.modificationDate] as? Date
            let size = (attrs[.size] as? NSNumber)?.uint64Value
            if modDate != lastTranscriptModDate || size != lastTranscriptSize {
                lastTranscriptModDate = modDate
                lastTranscriptSize = size
                isChanged = true
            }
        } else {
            isChanged = true
        }

        if isChanged {
            if let raw = environment.readTranscriptRaw(convID, provider) {
                let parsedSubagents = VitruvianCodeEngine.parseActiveSubagents(from: raw)
                if self.activeSubagents != parsedSubagents {
                    self.activeSubagents = parsedSubagents
                }
                if !isRunning, transcriptFollowerMode == .full, let reloaded = environment.readTranscript(convID, provider) {
                    let merged = Self.mergingTranscriptReload(existing: self.messages, reloaded: reloaded)
                    if merged != self.messages {
                        self.messages = merged
                    }
                }
            }
        }
    }

    private var modeOrChatIsActive: Bool {
        mode == .chat
    }

    /// Continues a past conversation: the next turn passes its id to the active provider.
    public func resume(_ summary: VitruvianCodeSessionSummary, configuration: VitruvianCodeConfiguration = VitruvianCodeConfiguration()) {
        // A turn still waiting for its model is dropped, not ended.
        awaitingModel = false
        awaitingWorktree = false
        resetLiveConnectionState()
        turn += 1
        connection = nil
        isRunning = false
        activity = nil
        replyID = nil
        sessionAllowedTools = []
        lastFailedPrompt = nil
        cliSlashCommands = []
        agentSlashCommands = []
        pickedMentions = []
        liveConfigOptionError = nil
        isUpdatingLiveConfigOption = false
        liveState.reset()
        compactionChipDismissed = false
        lastLiveFailure = nil
        rememberedConfigChoices = [:]
        lastTurnProviderID = nil
        lastTurnConnectionKind = nil
        lastTurnWasPersistent = false
        resetHandoffHistory()
        diffReviewGeneration &+= 1
        diffReviewTask?.cancel()
        diffReviewTask = nil
        // The last conversation's subagents are not this one's.
        activeSubagents = []
        conversationID = summary.id
        handoffThreadID = summary.id
        resumableSessionIDs.insert(summary.id)
        // The saved chat belongs to the agent it is opened under, which has seen all of it in
        // this session. Recording that lets a switch on the first turn be noticed: another agent
        // starts a new session handed the saved chat, and this one, coming back, resumes it.
        handoffRuns = [HandoffRun(ordinal: 0, providerID: effectiveProvider(for: configuration.activeProvider).id,
                                  userMessageID: nil, sessionID: summary.id, reachedAgent: true)]
        let folder = summary.workspace.trimmingCharacters(in: .whitespaces)
        resumedDirectory = !folder.isEmpty && environment.fileExists(folder)
            ? (folder, configuration.workingDirectory)
            : nil
        restoreChatModes(for: summary.id)
        restoreChatConnectionOverride(for: summary.id)
        let effectiveTitle = summary.title.isEmpty
            ? (summary.preview.split(separator: "\n").first.map(String.init) ?? "")
            : summary.title
        sessionTitle = effectiveTitle.isEmpty ? nil : effectiveTitle
        isResumed = true
        resetComposerExtras()

        if let loaded = environment.readTranscript(summary.id, configuration.activeProvider), !loaded.isEmpty {
            messages = loaded
        } else {
            var restored: [VitruvianCodeChatMessage] = []
            if !summary.preview.isEmpty {
                // The saved list's one-line preview stands in for a transcript that could not be
                // read. It is not the conversation, so it is not handed to another agent either.
                let preview = VitruvianCodeChatMessage(role: .user, text: summary.preview)
                restored.append(preview)
                handoffNoticeIDs.insert(preview.id)
            }
            let title = sessionTitle ?? strings.untitledSession
            let notice = VitruvianCodeChatMessage(
                role: .agent,
                text: strings.resumedSession(title: title, steps: summary.steps,
                                             provider: configuration.activeProvider.name)
            )
            restored.append(notice)
            handoffNoticeIDs.insert(notice.id)
            messages = restored
        }
        refreshPendingApproval()
        mode = .chat
        startTranscriptFollower(provider: configuration.activeProvider)
    }

    /// Effective approval mode for this chat before the plan switch overrides it.
    public func effectiveApprovalMode(for configuration: VitruvianCodeConfiguration) -> VitruvianCodeApprovalMode {
        chatApprovalMode ?? configuration.approvalMode
    }

    /// Effective plan mode for this chat: per-chat override when set, else the host's default.
    public var effectivePlanMode: Bool {
        chatPlanMode ?? host.planMode
    }

    /// Encodes a chat's two overrides for `host.chatModes`, each on its own:
    /// the mode's raw value (empty when only the plan switch is overridden,
    /// so the mode keeps following the global default), then `|plan` or
    /// `|noplan` when the plan switch is overridden. Nothing overridden is nil.
    public nonisolated static func encodeChatMode(mode: VitruvianCodeApprovalMode?, plan: Bool?) -> String? {
        guard mode != nil || plan != nil else { return nil }
        let modeWord = mode?.rawValue ?? ""
        guard let plan else { return modeWord }
        return modeWord + (plan ? "|plan" : "|noplan")
    }

    /// Decodes a `host.chatModes` entry back into its two overrides; nil for
    /// one that is not understood.
    public nonisolated static func decodeChatMode(_ raw: String) -> (mode: VitruvianCodeApprovalMode?, plan: Bool?)? {
        let parts = raw.split(separator: "|", omittingEmptySubsequences: false).map(String.init)
        guard let modeWord = parts.first, parts.count <= 2 else { return nil }
        var mode: VitruvianCodeApprovalMode?
        if !modeWord.isEmpty {
            guard let known = VitruvianCodeApprovalMode(rawValue: modeWord) else { return nil }
            mode = known
        }
        var plan: Bool?
        if parts.count == 2 {
            switch parts[1] {
            case "plan": plan = true
            case "noplan": plan = false
            default: return nil
            }
        }
        guard mode != nil || plan != nil else { return nil }
        return (mode, plan)
    }

    /// Takes in a plan mode the host changed (the Settings page): a chat with
    /// its own plan switch keeps it, any other follows the host.
    public func hostPlanModeDidChange() {
        syncPlanModeFromEffective()
    }

    private func syncPlanModeFromEffective() {
        let target = effectivePlanMode
        guard planMode != target else { return }
        isSyncingPlanMode = true
        planMode = target
        isSyncingPlanMode = false
    }

    private func persistCurrentChatMode() {
        guard let id = conversationID, !id.isEmpty else { return }
        var stored = host.chatModes
        if let value = Self.encodeChatMode(mode: chatApprovalMode, plan: chatPlanMode) {
            guard stored[id] != value else { return }
            stored[id] = value
        } else if stored.removeValue(forKey: id) == nil {
            return
        }
        host.chatModes = stored
    }

    private func restoreChatModes(for id: String) {
        isApplyingChatModeState = true
        if let raw = host.chatModes[id], let decoded = Self.decodeChatMode(raw) {
            chatApprovalMode = decoded.mode
            chatPlanMode = decoded.plan
        } else {
            chatApprovalMode = nil
            chatPlanMode = nil
        }
        isApplyingChatModeState = false
        syncPlanModeFromEffective()
    }

    private func clearChatModesForNewChat() {
        isApplyingChatModeState = true
        chatApprovalMode = nil
        chatPlanMode = nil
        isApplyingChatModeState = false
        syncPlanModeFromEffective()
    }

    fileprivate func setChatPlanMode(_ next: Bool) {
        isApplyingChatModeState = true
        chatPlanMode = next
        isApplyingChatModeState = false
        syncPlanModeFromEffective()
        persistCurrentChatMode()
    }

    private func assignConversationID(_ id: String) {
        guard !id.isEmpty else { return }
        conversationID = id
        recordHandoffSession(id)
        if chatApprovalMode != nil || chatPlanMode != nil {
            persistCurrentChatMode()
        }
        if chatConnectionOverride != nil {
            persistCurrentChatConnectionOverride()
        }
    }

    /// The model an Ollama (claude) chat on the Agent SDK starts its connection with, as
    /// `ClaudeSDKConnection` picks it; nil for any other provider or connection.
    static func ollamaSDKModel(
        provider: VitruvianCodeCLIProvider,
        configuration: VitruvianCodeConfiguration,
        ollamaDefaultModel: String
    ) -> String? {
        guard provider.route == .ollama, provider.runsOnClaudeSDK else { return nil }
        return OllamaClaude.model(configured: configuration.model, ollamaDefaultModel: ollamaDefaultModel)
    }

    /// Effective connection kind for this chat (`chatConnectionOverride` wins over provider setting).
    public func effectiveConnectionKind(for provider: VitruvianCodeCLIProvider) -> AgentConnectionKind? {
        // A registry agent has no command line: it always runs over ACP.
        if provider.route == .registry { return .acp }
        return chatConnectionOverride ?? provider.connection
    }

    private func effectiveProvider(for provider: VitruvianCodeCLIProvider) -> VitruvianCodeCLIProvider {
        var copy = provider
        copy.connection = effectiveConnectionKind(for: provider)
        return copy
    }

    private func persistCurrentChatConnectionOverride() {
        guard let id = conversationID, !id.isEmpty else { return }
        var stored = host.chatConnections
        if let override = chatConnectionOverride {
            guard stored[id] != override.rawValue else { return }
            stored[id] = override.rawValue
        } else if stored.removeValue(forKey: id) == nil {
            return
        }
        host.chatConnections = stored
    }

    private func restoreChatConnectionOverride(for id: String) {
        if let raw = host.chatConnections[id], let kind = AgentConnectionKind(rawValue: raw) {
            chatConnectionOverride = kind
        } else {
            chatConnectionOverride = nil
        }
    }

    private func clearChatConnectionOverrideForNewChat() {
        chatConnectionOverride = nil
    }

    /// Builds `PromptBlock`s for a turn: attachments first (`.image(path:)` for images,
    /// `@path` text for other files), followed by the prompt text.
    public nonisolated static func promptBlocks(
        text: String,
        attachments: [VitruvianCodeAttachment]
    ) -> [PromptBlock] {
        var blocks: [PromptBlock] = attachments.map { attachment in
            if attachment.isImage {
                return .image(path: attachment.url.path)
            }
            return .text("@" + attachment.url.path)
        }
        blocks.append(.text(text))
        return blocks
    }

    /// The agy flags for this turn: plan mode overrides the effective approval mode.
    public func turnConfiguration(_ configuration: VitruvianCodeConfiguration) -> VitruvianCodeConfiguration {
        var effective = configuration
        effective.approvalMode = effectiveApprovalMode(for: configuration)
        return Self.turnConfiguration(effective, planMode: effectivePlanMode)
    }

    /// The same rule for a plan mode taken earlier than now.
    private static func turnConfiguration(_ configuration: VitruvianCodeConfiguration,
                                          planMode: Bool) -> VitruvianCodeConfiguration {
        var turn = configuration
        if planMode { turn.approvalMode = .plan }
        return turn
    }

    private var strings: VitruvianCodeHostStrings { host.strings }

    /// Starts a turn with the bot's own settings. A turn that cannot start
    /// says why in the conversation.
    public func send(_ prompt: String, configuration: VitruvianCodeConfiguration, agentPath: String?) {
        let text = prompt.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !text.isEmpty, !isRunning else { return }
        draft = ""
        mode = .chat
        messages.append(VitruvianCodeChatMessage(role: .user, text: text, createdAt: Date()))
        // A prompt the history already holds, anywhere in it, is neither
        // added again nor moved to the end; a new one goes last and the
        // host is given the most recent ones to keep.
        if !promptHistory.contains(text) {
            promptHistory.append(text)
            host.promptHistory = Array(promptHistory.suffix(Self.savedPromptHistoryLimit))
        }
        historyIndex = -1
        lastFailedPrompt = nil
        lastTurnConfiguration = configuration
        lastTurnAgentPath = agentPath
        // What goes with this turn is taken now, and the composer is clear
        // of it: the next prompt starts with no attachments and no fork.
        let turnAttachments = attachments
        let turnPickedMentions = pickedMentions
        lastTurnAttachments = turnAttachments
        lastTurnPickedMentions = turnPickedMentions
        let fork = forkNextTurn && conversationID != nil
        attachments = []
        pickedMentions = []
        forkNextTurn = false

        var effectiveConfig = configuration
        effectiveConfig.approvalMode = effectiveApprovalMode(for: configuration)
        let effectivePlan = effectivePlanMode
        let modes = AgentTurnModes(
            plan: effectivePlan,
            worktree: worktreeMode,
            attachments: turnAttachments,
            fork: fork
        )

        // A command of the user's own is not agy: it has its own program,
        // found from its template, and its own way of answering.
        if configuration.activeProvider.route == .custom {
            sendCommand(
                text: text,
                fullPrompt: VitruvianCodeSupport.promptWithAttachments(text, turnAttachments),
                configuration: effectiveConfig,
                modes: modes
            )
            return
        }
        guard let agentPath else {
            // Named for the provider that was to run the turn: it is
            // Claude's program that is missing when Claude is chosen.
            let reason = strings.missingProgram(of: configuration.activeProvider)
            messages.append(VitruvianCodeChatMessage(role: .agent, text: reason, isError: true, createdAt: Date()))
            // A live connection that cannot start gets the error card, with
            // Retry and "Use command line for this chat", like a crash does.
            recordLiveStartFailure(reason: reason, prompt: text, configuration: configuration)
            // With the chat out of sight nobody sees that bubble, so the
            // host is told as it is of any other failed turn.
            report(VitruvianCodeTurnNotice(providerName: providerName, text: "", failed: true, endedCleanly: false,
                                        failureDetail: reason))
            return
        }
        // Plan mode and worktree mode are the user's as they stand now, when
        // the prompt is sent. A turn that has to wait before it starts (see
        // below) runs with these, whatever is switched while it waits: a
        // prompt sent in plan mode must not start outside it.
        let current = beginTurn(configuration: effectiveConfig, planMode: effectivePlan, followsTranscript: true)
        let model = effectiveConfig.model.trimmingCharacters(in: .whitespaces)
        // Whatever is run as Ollama needs a model, not the built-in provider alone.
        guard effectiveConfig.activeProvider.route == .ollama, model.isEmpty else {
            launch(text, configuration: effectiveConfig, agentPath: agentPath, modes: modes,
                   pickedMentions: turnPickedMentions,
                   ollamaDefaultModel: VitruvianCodeSupport.ollamaFallbackModel, turn: current)
            return
        }
        // Ollama must be told a model and the settings name none, so it is
        // asked which ones it has. That runs a program, so the turn waits
        // for it off the main thread, already showing as running.
        awaitingModel = true
        let runProgram = environment.runProgram
        Task { [weak self] in
            let listing = await runProgram("ollama", ["list"])
            guard let self, self.awaitingModel, current == self.turn else { return }
            self.awaitingModel = false
            self.launch(text, configuration: effectiveConfig, agentPath: agentPath, modes: modes,
                        pickedMentions: turnPickedMentions,
                        ollamaDefaultModel: VitruvianCodeSupport.ollamaDefaultModel(fromList: listing), turn: current)
        }
    }

    /// Puts a new turn on screen as running: an empty reply to fill, the
    /// clock started. Returns the turn's number, which its callbacks carry
    /// so that those of a turn since stopped or replaced are dropped.
    private func beginTurn(
        configuration: VitruvianCodeConfiguration,
        planMode: Bool,
        followsTranscript: Bool
    ) -> Int {
        turn += 1
        noise = []
        stoppedByUser = false
        reportedError = false
        reportedErrorText = nil
        turnStartedPrompt = false
        turnReceivedUsageLimit = false
        turnFailure = nil
        lastLiveFailure = nil
        _ = liveState.clearUsageLimitIfExpired(now: Date())
        currentToolCalls = 0
        awaitingAnswers = []
        turnInputClosed = false
        turnReportedContext = false
        thinkingStartedAt = nil
        // The files as they are before the agent touches them, for Undo
        // Turn. Outside a git repository (or in read-only plan mode or an
        // isolated git worktree) there is none, and no undo.
        let directory = workingDirectory(for: configuration)
        undoCheckpoint = (planMode || worktreeMode) ? nil : takeCheckpoint(directory)
        undoCheckpointDirectory = undoCheckpoint == nil ? nil : directory
        let model = configuration.model.trimmingCharacters(in: .whitespaces)
        let reply = VitruvianCodeChatMessage(role: .agent, text: "", modelName: model.isEmpty ? nil : model,
                                          createdAt: Date())
        replyID = reply.id
        messages.append(reply)
        isRunning = true
        if followsTranscript { startTranscriptFollower(provider: configuration.activeProvider) }
        activity = nil
        elapsedSeconds = 0
        elapsedTimer?.invalidate()
        elapsedTimer = Timer.scheduledTimer(withTimeInterval: 1.0, repeats: true) { [weak self] _ in
            MainActor.assumeIsolated {
                self?.elapsedSeconds += 1
            }
        }
        return turn
    }

    /// One turn of a provider's own command, as the standalone app runs
    /// one. The template gives the program and its arguments, with the
    /// prompt as part of exactly one of them; the program is started
    /// directly, never through a shell. A plain command has no plan flag,
    /// so in plan mode the rules go in front of the prompt instead.
    private func sendCommand(
        text: String,
        fullPrompt: String,
        configuration: VitruvianCodeConfiguration,
        modes: AgentTurnModes
    ) {
        let template = configuration.activeProvider.commandTemplate
        guard let command = VitruvianCodeSupport.providerCommand(
            template: template,
            prompt: modes.plan ? VitruvianCodeSupport.planModePrompt(fullPrompt) : fullPrompt,
            model: configuration.model) else {
            refuse(fullPrompt, saying: strings.invalidCommandTemplate(template))
            return
        }
        // A template that would take its program's name from the prompt has
        // no program (see `providerCommand`): it is refused as a program
        // that is not installed, naming the word as written. A program that
        // is looked for and not found is named as it was looked for. Either
        // way the sentence is the provider's `missingProgram`, the one a
        // settings page shows, so the two always name the same program.
        guard !command.executable.isEmpty,
              let path = VitruvianCodeSupport.executablePath(
                  named: command.executable,
                  pathVariable: environment.processEnvironment["PATH"] ?? "",
                  isExecutable: environment.isExecutable,
                  fileExists: environment.fileExists) else {
            refuse(fullPrompt, saying: strings.missingProgram(of: configuration.activeProvider,
                                                              model: configuration.model))
            return
        }
        // A plain command keeps no transcript to follow.
        let current = beginTurn(configuration: configuration, planMode: modes.plan, followsTranscript: false)
        launch(
            text,
            configuration: configuration,
            agentPath: path,
            modes: modes,
            ollamaDefaultModel: VitruvianCodeSupport.ollamaFallbackModel,
            isCustomCommand: true,
            fullPromptForFailure: fullPrompt,
            turn: current
        )
    }

    /// A command that cannot even start says why in the conversation, and
    /// leaves the prompt ready to be tried again. Whatever the reason (no
    /// such program, an empty template, a template refused because the
    /// prompt would name the program), the host is told as it is of any
    /// other failed turn, in the bubble's words: with the chat out of
    /// sight the bubble is seen by nobody.
    private func refuse(_ prompt: String, saying reason: String) {
        messages.append(VitruvianCodeChatMessage(role: .agent, text: reason, isError: true, createdAt: Date()))
        lastFailedPrompt = prompt
        report(VitruvianCodeTurnNotice(providerName: providerName, text: "", failed: true, endedCleanly: false,
                                    failureDetail: reason))
    }

    private func commandDidExit(_ status: Int32, outcome: VitruvianCodeCommandOutcome, printed: String, turn current: Int) {
        guard current == turn else { return }
        connection = nil
        isRunning = false
        activity = nil
        elapsedTimer?.invalidate()
        elapsedTimer = nil
        var completedReply = ""
        var failed = false
        var endedCleanly = false
        // The words of the error bubble, when the turn ends in one.
        var failureDetail: String?
        if stoppedByUser || outcome == .stopped {
            // What arrived before the stop stays, as in any other turn.
            replace(reply: printed.isEmpty ? strings.replyStopped : printed, isError: false)
            completedReply = printed
            failed = printed.isEmpty && status != 0
        } else {
            switch outcome {
            case .reply(let text):
                replace(reply: text, isError: false)
                completedReply = text
                endedCleanly = true
            case .failed(let code, let errors):
                let reason = errors.isEmpty ? strings.commandExited(status: code) : errors
                replace(reply: reason, isError: true)
                failureDetail = reason
                failed = true
            case .noOutput, .stopped:
                replace(reply: strings.commandNoOutput, isError: true)
                failureDetail = strings.commandNoOutput
                failed = true
            }
            if failed { lastFailedPrompt = messages.last(where: { $0.role == .user })?.text }
        }
        report(VitruvianCodeTurnNotice(providerName: providerName, text: completedReply,
                                    failed: failed, endedCleanly: endedCleanly, failureDetail: failureDetail))
        elapsedSeconds = 0
        replyID = nil
        sendQueuedPrompt(afterCleanTurn: !stoppedByUser && !failed)
    }

    /// Tells the app a turn ended.
    private func report(_ notice: VitruvianCodeTurnNotice) {
        inboxCenter.recordTurnNotice(
            notice,
            sessionID: conversationID,
            worktreeName: worktreeMode ? "worktree" : nil,
            durationSeconds: elapsedSeconds
        )
        if let checkpoint = undoCheckpoint {
            let promptText = messages.last(where: { $0.role == .user })?.text ?? "Agent turn"
            let replySteps = (replyID.flatMap { id in messages.first { $0.id == id } } ?? messages.last { $0.role == .agent })?.toolSteps ?? []
            var aiAdded = 0
            var aiRemoved = 0
            for step in replySteps where step.kind == .edit || step.kind == .write {
                if let newText = step.diffNew, !newText.isEmpty {
                    aiAdded += newText.components(separatedBy: .newlines).count
                }
                if let oldText = step.diffOld, !oldText.isEmpty {
                    aiRemoved += oldText.components(separatedBy: .newlines).count
                }
            }
            if aiAdded == 0, aiRemoved == 0, !notice.text.isEmpty {
                aiAdded = max(1, notice.text.components(separatedBy: .newlines).count)
            }
            checkpointTimeline.recordTurnCheckpoint(
                promptPreview: String(promptText.prefix(120)),
                commitOrStashRef: checkpoint,
                aiAddedLines: aiAdded,
                aiRemovedLines: aiRemoved
            )
        }
        if let onTurnFinished {
            onTurnFinished(notice)
        } else {
            // Built without an engine there is no window to be away from:
            // the host's in-app notice is due, its notification is not.
            host.turnFinished(notice, isChatVisible: true)
        }
    }

    /// Starts the agent for a turn `send` has already put on screen, in
    /// the modes the prompt was sent in, not the ones set by now.
    private func launch(
        _ text: String,
        configuration: VitruvianCodeConfiguration,
        agentPath: String,
        modes: AgentTurnModes,
        pickedMentions: [String] = [],
        ollamaDefaultModel: String,
        isCustomCommand: Bool = false,
        fullPromptForFailure: String? = nil,
        turn current: Int
    ) {
        if !isCustomCommand, isConnectionLockedAfterFailures {
            // The refused prompt is still a turn of the chat, so later turns keep their numbers.
            _ = beginHandoffRun(providerID: effectiveProvider(for: configuration.activeProvider).id)
            let lockReason = strings.connectionLocked(count: Self.maxConsecutiveRestartFailures)
            let lockMessage = lastRestartFailureMessage.map { "\(lockReason) (\($0))" } ?? lockReason
            reportedError = true
            reportedErrorText = lockMessage
            lastLiveFailure = AgentLiveFailure(
                message: lastRestartFailureMessage ?? lockMessage,
                detail: nil,
                source: lastLiveFailure?.source ?? .generic,
                isLocked: true,
                restartFailureCount: consecutiveRestartFailures
            )
            if currentReplyText.isEmpty { removeReply() }
            messages.append(VitruvianCodeChatMessage(role: .agent, text: lockMessage, isError: true, createdAt: Date()))
            connection = nil
            isRunning = false
            stopTranscriptFollower()
            elapsedTimer?.invalidate()
            elapsedTimer = nil
            replyID = nil
            lastFailedPrompt = messages.last(where: { $0.role == .user })?.text
            report(VitruvianCodeTurnNotice(providerName: providerName, text: "", failed: true, endedCleanly: false, failureDetail: lockMessage))
            return
        }

        cancelIdleConnectionShutdown()

        if !isCustomCommand, let existing = liveConnection, !existing.isConnected {
            discardLiveConnection(existing)
        }

        let effectiveProv = effectiveProvider(for: configuration.activeProvider)
        let turnConfiguration = Self.turnConfiguration(configuration, planMode: modes.plan)
        let directory = workingDirectory(for: configuration)
        let agentSwitchStartsFresh = isCustomCommand ? false : beginHandoffRun(providerID: effectiveProv.id)
        let usesDefaultCommandLine = (effectiveProv.connection ?? .commandLine) == .commandLine
            && !environment.hasCustomMakeConnection
        let wantsWorktree = !isCustomCommand
            && !usesDefaultCommandLine
            && modes.worktree
            && VitruvianCodeSupport.isGitRepo(at: URL(fileURLWithPath: directory))

        if !isCustomCommand,
           let reusable = liveConnection,
           reusable.isConnected,
           liveConnectionProviderID == effectiveProv.id,
           liveConnectionKind == effectiveProv.connection,
           liveConnectionOllamaModel == Self.ollamaSDKModel(
               provider: effectiveProv, configuration: configuration, ollamaDefaultModel: ollamaDefaultModel),
           liveConnectionWorktree == wantsWorktree,
           // A worktree connection keeps the worktree rule; any other runs
           // only in the folder it was started in.
           wantsWorktree || liveConnectionDirectory == directory,
           (!wantsWorktree || liveWorktreePath != nil) {
            connection = reusable
            lastTurnWasPersistent = true
            hasReceivedTurnFinishedEvent = false
            let mentionDirectory = liveWorktreePath ?? directory
            let baseBlocks = Self.promptBlocks(
                text: handoffPrompt(text, attachments: modes.attachments, freshSession: false).text,
                attachments: modes.attachments)
            let hasMentionCandidates = !VitruvianCodeMention.extractCandidates(
                in: text,
                pickedMentions: pickedMentions
            ).isEmpty
            Task { @MainActor [weak self] in
                guard let self, current == self.turn else { return }
                let blocks: [PromptBlock]
                if hasMentionCandidates {
                    let mentionResolution = await Task.detached(priority: .userInitiated) {
                        Self.resolveLiveMentions(
                            in: text,
                            pickedMentions: pickedMentions,
                            workingDirectory: mentionDirectory
                        )
                    }.value
                    guard current == self.turn else { return }
                    if self.stoppedByUser {
                        self.agentDidExit(0, turn: current)
                        self.scheduleIdleConnectionShutdown()
                        return
                    }
                    for blockedPath in mentionResolution.blockedPaths {
                        self.insertFreshSessionNotice(self.strings.mentionOutsideWorkspace(blockedPath))
                    }
                    blocks = baseBlocks + mentionResolution.resourcePaths.map { PromptBlock.resource(path: $0) }
                } else {
                    if self.stoppedByUser {
                        self.agentDidExit(0, turn: current)
                        self.scheduleIdleConnectionShutdown()
                        return
                    }
                    blocks = baseBlocks
                }
                do {
                    try await reusable.syncMode(
                        approvalMode: configuration.approvalMode,
                        planSwitch: modes.plan
                    )
                    guard current == self.turn else { return }
                    if self.stoppedByUser {
                        self.agentDidExit(0, turn: current)
                        self.scheduleIdleConnectionShutdown()
                        return
                    }
                    self.turnStartedPrompt = true
                    let stopReason = try await reusable.prompt(blocks)
                    await self.waitForTurnFinishedEvent()
                    guard current == self.turn else { return }
                    if stopReason == .cancelled {
                        self.stoppedByUser = true
                    }
                    self.agentDidExit(stopReason == .error ? 1 : 0, turn: current)
                    self.scheduleIdleConnectionShutdown()
                } catch {
                    self.discardLiveConnection(reusable)
                    await reusable.stop()
                    guard current == self.turn else { return }
                    if self.stoppedByUser {
                        self.agentDidExit(0, turn: current)
                        return
                    }
                    self.launchDidFail(
                        error: error,
                        isCustomCommand: false,
                        fullPromptForFailure: fullPromptForFailure
                    )
                }
            }
            return
        }

        var forceFreshSession = false
        if !isCustomCommand {
            // The folder was changed under a chat that already has a session:
            // the session belongs to the old folder, so the chat starts a new
            // one here, and says so (the agent does not carry the context over).
            if !wantsWorktree,
               conversationID?.isEmpty == false,
               let previous = lastLaunchDirectory,
               previous != directory {
                forceFreshSession = true
            }
            retireLiveConnection()
            if !wantsWorktree && liveWorktreePath != nil {
                liveWorktreePath = nil
                forceFreshSession = true
            }
        }

        if wantsWorktree, liveWorktreePath == nil {
            awaitingWorktree = true
            let shouldStartFresh = (conversationID?.isEmpty == false) || isResumed
            Task { @MainActor [weak self] in
                guard let self, current == self.turn, self.isRunning, !self.stoppedByUser else { return }
                let worktree = await self.worktreeManager.createWorktree(
                    taskName: "chat-\(current)",
                    baseRepositoryPath: directory,
                    provider: configuration.activeProvider,
                    runGit: self.environment.runProgramChecked
                )
                if current == self.turn {
                    self.awaitingWorktree = false
                }
                guard current == self.turn, self.isRunning, !self.stoppedByUser else {
                    if case .ready = worktree.setupStatus {
                        _ = await self.worktreeManager.removeWorktree(
                            id: worktree.id,
                            force: true,
                            deleteBranch: true,
                            runGit: self.environment.runProgramChecked
                        )
                    }
                    return
                }
                guard case .ready = worktree.setupStatus else {
                    let detail: String
                    if case .failed(let reason) = worktree.setupStatus, !reason.isEmpty {
                        detail = "\(self.strings.worktreeCreationFailed) (\(reason))"
                    } else {
                        detail = self.strings.worktreeCreationFailed
                    }
                    self.failTurnBeforeLaunch(reason: detail)
                    return
                }
                self.liveWorktreePath = worktree.worktreePath
                self.launchResolved(
                    text,
                    resolvedDirectory: worktree.worktreePath,
                    configuration: configuration,
                    turnConfiguration: turnConfiguration,
                    agentPath: agentPath,
                    modes: modes,
                    pickedMentions: pickedMentions,
                    ollamaDefaultModel: ollamaDefaultModel,
                    isCustomCommand: false,
                    fullPromptForFailure: fullPromptForFailure,
                    forceFreshSession: shouldStartFresh,
                    agentSwitchStartsFresh: agentSwitchStartsFresh,
                    turn: current
                )
            }
            return
        }

        let resolvedDirectory = liveWorktreePath ?? directory
        launchResolved(
            text,
            resolvedDirectory: resolvedDirectory,
            configuration: configuration,
            turnConfiguration: turnConfiguration,
            agentPath: agentPath,
            modes: modes,
            pickedMentions: pickedMentions,
            ollamaDefaultModel: ollamaDefaultModel,
            isCustomCommand: isCustomCommand,
            fullPromptForFailure: fullPromptForFailure,
            forceFreshSession: forceFreshSession,
            agentSwitchStartsFresh: agentSwitchStartsFresh,
            turn: current
        )
    }

    private func launchResolved(
        _ text: String,
        resolvedDirectory: String,
        configuration: VitruvianCodeConfiguration,
        turnConfiguration: VitruvianCodeConfiguration,
        agentPath: String,
        modes: AgentTurnModes,
        pickedMentions: [String] = [],
        ollamaDefaultModel: String,
        isCustomCommand: Bool,
        fullPromptForFailure: String?,
        forceFreshSession: Bool = false,
        agentSwitchStartsFresh: Bool = false,
        turn current: Int
    ) {
        let effectiveProv = effectiveProvider(for: configuration.activeProvider)
        if lastTurnProviderID != nil,
           lastTurnProviderID != effectiveProv.id
               || lastTurnConnectionKind != effectiveProv.connection {
            cliSlashCommands = []
            agentSlashCommands = []
            rememberedConfigChoices = [:]
        }
        // A session belongs to the agent that made it: another agent cannot resume it (agy
        // answered Claude's ID with "Failed to read session"). As in T3 Code, a switch to an
        // agent new to the chat starts a new session that is handed the chat so far
        // (`beginHandoffRun`); the same agent on another connection resumes.
        let forceFreshSession = forceFreshSession || agentSwitchStartsFresh
        lastTurnProviderID = effectiveProv.id
        lastTurnConnectionKind = effectiveProv.connection
        if !isCustomCommand, forceFreshSession {
            conversationID = nil
            liveState.reset()
        }
        let handoff = isCustomCommand ? (text: text, delivery: HandoffDelivery.none)
            : handoffPrompt(text, attachments: modes.attachments, freshSession: forceFreshSession)
        if !isCustomCommand, forceFreshSession {
            // The chat promises a summary only when one goes with this prompt or the next.
            insertFreshSessionNotice(handoff.delivery == .none
                ? strings.worktreeFreshSessionNotice : strings.agentSwitchHandoffNotice)
        }
        let spec = AgentConnectionSpec(
            kind: effectiveProv.connection ?? .commandLine,
            provider: effectiveProv,
            configuration: turnConfiguration,
            agentPath: agentPath,
            workingDirectory: resolvedDirectory,
            ollamaDefaultModel: ollamaDefaultModel,
            turnModes: modes,
            environment: environment.processEnvironment,
            liveModeProvider: { [weak self] in
                guard let self else { return (turnConfiguration.approvalMode, modes.plan) }
                let base = self.engine?.configuration ?? self.lastTurnConfiguration ?? configuration
                return (self.effectiveApprovalMode(for: base), self.effectivePlanMode)
            },
            signInMethodID: isCustomCommand ? nil : pendingSignInMethodID
        )
        if !isCustomCommand { pendingSignInMethodID = nil }
        let turnConnection = environment.makeConnection(spec)
        connection = turnConnection
        let blocks = Self.promptBlocks(text: handoff.text, attachments: modes.attachments)
        let sessionRequest = AgentSessionRequest(
            workingDirectory: resolvedDirectory,
            resumeSessionID: isCustomCommand ? nil : resumableConversationID
        )

        if let immediate = turnConnection as? any _ImmediateAgentConnection {
            lastTurnWasPersistent = false
            do {
                let startedID = immediate.beginImmediateSession(sessionRequest)
                if !startedID.isEmpty, !isCustomCommand {
                    assignConversationID(startedID)
                }
                try immediate.beginImmediatePrompt(
                    blocks,
                    onEvent: { [weak self] event in
                        guard let self, current == self.turn else { return }
                        self.handle(event: event)
                    },
                    onNoise: { [weak self] trimmed in
                        guard let self, current == self.turn else { return }
                        self.noise = Array((self.noise + [trimmed]).suffix(5))
                    },
                    onAgentExit: { [weak self] status in
                        self?.agentDidExit(status, turn: current)
                    },
                    onCommandPartial: { [weak self] printed in
                        guard let self, current == self.turn else { return }
                        self.replace(reply: printed, isError: false)
                    },
                    onCommandExit: { [weak self] status, outcome, printed in
                        self?.commandDidExit(status, outcome: outcome, printed: printed, turn: current)
                    }
                )
            } catch {
                launchDidFail(
                    error: error,
                    isCustomCommand: isCustomCommand,
                    fullPromptForFailure: fullPromptForFailure
                )
            }
            return
        }

        if let persistent = turnConnection as? any PersistentAgentConnection, !isCustomCommand {
            lastTurnWasPersistent = true
            retireLiveConnection()
            liveConnection = persistent
            liveConnectionProviderID = effectiveProv.id
            liveConnectionKind = effectiveProv.connection
            liveConnectionOllamaModel = Self.ollamaSDKModel(
                provider: effectiveProv, configuration: configuration, ollamaDefaultModel: ollamaDefaultModel)
            liveConnectionWorktree = (liveWorktreePath != nil && resolvedDirectory == liveWorktreePath)
            liveConnectionDirectory = resolvedDirectory
            lastLaunchDirectory = resolvedDirectory
            hasReceivedTurnFinishedEvent = false

            let drainTask = Task { @MainActor [weak self] in
                for await event in persistent.events {
                    guard let self else { break }
                    self.handle(event: event)
                    if case .finished = event {
                        self.markTurnFinishedEventReceived()
                    }
                }
                guard let self else { return }
                self.markTurnFinishedEventReceived()
                if self.liveConnection === persistent {
                    self.discardLiveConnection(persistent)
                    if self.pendingConnectionStops.isEmpty {
                        self.cancelPendingApprovalCards()
                    }
                }
            }
            liveEventDrainTask = drainTask

            Task { @MainActor [weak self] in
                guard let self, current == self.turn else {
                    drainTask.cancel()
                    await persistent.stop()
                    return
                }
                if self.stoppedByUser {
                    self.discardLiveConnection(persistent)
                    drainTask.cancel()
                    await persistent.stop()
                    self.agentDidExit(0, turn: current)
                    return
                }
                let request = AgentSessionRequest(
                    workingDirectory: resolvedDirectory,
                    resumeSessionID: self.resumableConversationID
                )

                let configEventsBeforeStart = self.configOptionsEventCount
                var turnBlocks = blocks
                do {
                    let startedID = try await persistent.start(request)
                    guard current == self.turn else {
                        await persistent.stop()
                        return
                    }
                    if let replacement = self.takeStartedSession(
                        startedID, requested: request.resumeSessionID, text: text,
                        attachments: modes.attachments, providerID: effectiveProv.id) {
                        turnBlocks = Self.promptBlocks(text: replacement, attachments: modes.attachments)
                    }
                    self.consecutiveRestartFailures = 0
                    self.isConnectionLockedAfterFailures = false
                    self.lastRestartFailureMessage = nil
                    // A new live session may have loaded other servers: an open panel follows.
                    if self.mcpStatusPanel != nil {
                        Task { @MainActor [weak self] in
                            guard let self else { return }
                            await self.refreshMCPStatus(configuration: configuration)
                        }
                    }
                    if !startedID.isEmpty {
                        self.assignConversationID(startedID)
                        if !self.isFollowerActive {
                            self.startTranscriptFollower(provider: configuration.activeProvider)
                        }
                    }
                    if self.stoppedByUser {
                        if !persistent.isConnected {
                            self.discardLiveConnection(persistent)
                            await persistent.stop()
                            await drainTask.value
                        }
                        self.agentDidExit(0, turn: current)
                        self.scheduleIdleConnectionShutdown()
                        return
                    }
                } catch {
                    self.discardLiveConnection(persistent)
                    await persistent.stop()
                    await drainTask.value
                    if self.stoppedByUser {
                        guard current == self.turn else { return }
                        self.agentDidExit(0, turn: current)
                        return
                    }
                    self.consecutiveRestartFailures += 1
                    if self.consecutiveRestartFailures >= Self.maxConsecutiveRestartFailures {
                        self.isConnectionLockedAfterFailures = true
                    }
                    guard current == self.turn else { return }
                    self.launchDidFail(
                        error: error,
                        isCustomCommand: false,
                        fullPromptForFailure: fullPromptForFailure
                    )
                    self.lastRestartFailureMessage = self.reportedErrorText
                    return
                }

                do {
                    try await persistent.syncMode(
                        approvalMode: configuration.approvalMode,
                        planSwitch: modes.plan
                    )
                    try await self.reapplyRememberedConfig(
                        on: persistent,
                        eventsBeforeStart: configEventsBeforeStart
                    )
                    guard current == self.turn else { return }
                    if self.stoppedByUser {
                        self.agentDidExit(0, turn: current)
                        self.scheduleIdleConnectionShutdown()
                        return
                    }
                    let persistentBlocks: [PromptBlock]
                    if !VitruvianCodeMention.extractCandidates(in: text, pickedMentions: pickedMentions).isEmpty {
                        let mentionResolution = await Task.detached(priority: .userInitiated) {
                            Self.resolveLiveMentions(
                                in: text,
                                pickedMentions: pickedMentions,
                                workingDirectory: resolvedDirectory
                            )
                        }.value
                        guard current == self.turn else { return }
                        if self.stoppedByUser {
                            self.agentDidExit(0, turn: current)
                            self.scheduleIdleConnectionShutdown()
                            return
                        }
                        for blockedPath in mentionResolution.blockedPaths {
                            self.insertFreshSessionNotice(self.strings.mentionOutsideWorkspace(blockedPath))
                        }
                        persistentBlocks = turnBlocks + mentionResolution.resourcePaths.map { PromptBlock.resource(path: $0) }
                    } else {
                        persistentBlocks = turnBlocks
                    }
                    self.turnStartedPrompt = true
                    let stopReason = try await persistent.prompt(persistentBlocks)
                    await self.waitForTurnFinishedEvent()
                    guard current == self.turn else { return }
                    if stopReason == .cancelled {
                        self.stoppedByUser = true
                    }
                    self.agentDidExit(stopReason == .error ? 1 : 0, turn: current)
                    self.scheduleIdleConnectionShutdown()
                } catch {
                    self.discardLiveConnection(persistent)
                    await persistent.stop()
                    await drainTask.value
                    guard current == self.turn else { return }
                    if self.stoppedByUser {
                        self.agentDidExit(0, turn: current)
                        return
                    }
                    self.launchDidFail(
                        error: error,
                        isCustomCommand: false,
                        fullPromptForFailure: fullPromptForFailure
                    )
                }
            }
            return
        }

        // A connection used only through the protocol. Its events are drained
        // to the end of the stream, which the connection ends when the turn
        // does, so that every event it sent is handled, in order, before the
        // turn is completed.
        let drain = Task { @MainActor [weak self] () -> DrainedTurn in
            var drained = DrainedTurn()
            for await event in turnConnection.events {
                guard let self, current == self.turn else { continue }
                if isCustomCommand {
                    // A command of the user's own prints text: what it printed
                    // is the reply, as for the command-line turn.
                    switch event {
                    case .text(let delta):
                        drained.printed += delta
                        self.replace(reply: drained.printed, isError: false)
                    case .connectionFailed(let failure):
                        drained.error = failure.message
                    case .finished(_, let response, let error, _, _):
                        drained.response = response
                        drained.error = error ?? drained.error
                    default:
                        break
                    }
                } else {
                    self.handle(event: event)
                }
            }
            return drained
        }
        Task { @MainActor [weak self] in
            guard let self, current == self.turn else {
                drain.cancel()
                return
            }
            if self.stoppedByUser {
                await turnConnection.stop()
                _ = await drain.value
                if isCustomCommand {
                    self.commandDidExit(15, outcome: .stopped, printed: "", turn: current)
                } else {
                    self.agentDidExit(0, turn: current)
                }
                return
            }
            do {
                let startedID = try await turnConnection.start(sessionRequest)
                guard current == self.turn else {
                    drain.cancel()
                    return
                }
                var turnBlocks = blocks
                if !isCustomCommand, let replacement = self.takeStartedSession(
                    startedID, requested: sessionRequest.resumeSessionID, text: text,
                    attachments: modes.attachments, providerID: effectiveProv.id) {
                    turnBlocks = Self.promptBlocks(text: replacement, attachments: modes.attachments)
                }
                if !startedID.isEmpty, !isCustomCommand {
                    self.assignConversationID(startedID)
                }
                if self.stoppedByUser {
                    await turnConnection.stop()
                    let drained = await drain.value
                    guard current == self.turn else { return }
                    if isCustomCommand {
                        let printed = drained.printed.trimmingCharacters(in: .whitespacesAndNewlines)
                        self.commandDidExit(15, outcome: .stopped, printed: printed, turn: current)
                    } else {
                        self.agentDidExit(0, turn: current)
                    }
                    return
                }
                let stopReason = try await turnConnection.prompt(turnBlocks)
                // The connection ends its stream when the turn ends. Take in
                // everything it sent, to the end, before completing the turn.
                let drained = await drain.value
                await turnConnection.stop()
                guard current == self.turn else { return }
                if let cli = turnConnection as? CommandLineConnection, !cli.noiseLines.isEmpty {
                    self.noise = Array((self.noise + cli.noiseLines).suffix(5))
                }
                if stopReason == .cancelled {
                    self.stoppedByUser = true
                }
                if isCustomCommand {
                    let printed = drained.printed.trimmingCharacters(in: .whitespacesAndNewlines)
                    let text = printed.isEmpty
                        ? (drained.response ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
                        : printed
                    let status: Int32
                    let outcome: VitruvianCodeCommandOutcome
                    if stopReason == .cancelled {
                        status = 15
                        outcome = .stopped
                    } else if stopReason == .error || drained.error != nil {
                        status = 1
                        outcome = text.isEmpty
                            ? .failed(status: 1, errors: String((drained.error ?? "").prefix(300)))
                            : .reply(text)
                    } else {
                        status = 0
                        outcome = text.isEmpty ? .noOutput : .reply(text)
                    }
                    self.commandDidExit(status, outcome: outcome, printed: text, turn: current)
                } else {
                    // A refusal is a turn that ended, as a command-line agent's
                    // exit 0; only an error is a bad exit.
                    self.agentDidExit(stopReason == .error ? 1 : 0, turn: current)
                }
            } catch {
                await turnConnection.stop()
                let drained = await drain.value
                guard current == self.turn else { return }
                if self.stoppedByUser {
                    if isCustomCommand {
                        let printed = drained.printed.trimmingCharacters(in: .whitespacesAndNewlines)
                        self.commandDidExit(15, outcome: .stopped, printed: printed, turn: current)
                    } else {
                        self.agentDidExit(0, turn: current)
                    }
                    return
                }
                self.launchDidFail(
                    error: error,
                    drained: drained,
                    isCustomCommand: isCustomCommand,
                    fullPromptForFailure: fullPromptForFailure
                )
            }
        }
    }

    /// What the events of a custom command's turn came to, when drained.
    private struct DrainedTurn: Sendable {
        var printed = ""
        var response: String?
        var error: String?
    }

    private func launchDidFail(
        error: any Error,
        drained: DrainedTurn? = nil,
        isCustomCommand: Bool,
        fullPromptForFailure: String?
    ) {
        connection = nil
        isRunning = false
        expirePendingQuestionCards()
        refreshPendingApproval()
        if !isCustomCommand {
            stopTranscriptFollower()
        }
        elapsedTimer?.invalidate()
        elapsedTimer = nil
        let reason: String
        if isCustomCommand {
            reason = drained?.error
                ?? (error as? LocalizedError)?.errorDescription
                ?? error.localizedDescription
            replace(reply: reason, isError: true)
            if let fullPromptForFailure {
                lastFailedPrompt = fullPromptForFailure
            }
        } else if reportedError {
            // The connection already emitted `.connectionFailed(failure)` with its
            // original `failure.message` in a bubble of its own; remove the empty
            // placeholder reply rather than appending a generic second error bubble,
            // unless the turn was interrupted mid-prompt (in which case keep the reply
            // marked `"interrupted"` so the conversation shows the interrupted state).
            if turnStartedPrompt && lastTurnWasPersistent && !stoppedByUser, let idx = replyIndex() {
                messages[idx].stopReason = "interrupted"
            } else if currentReplyText.isEmpty {
                removeReply()
            }
            reason = reportedErrorText ?? strings.agentFailed
            lastFailedPrompt = messages.last(where: { $0.role == .user })?.text
        } else {
            if turnStartedPrompt && lastTurnWasPersistent && !stoppedByUser, let idx = replyIndex() {
                messages[idx].stopReason = "interrupted"
                let desc = (error as? LocalizedError)?.errorDescription ?? error.localizedDescription
                reason = desc.isEmpty ? strings.agentFailed : desc
            } else {
                // When the agent itself refused the turn and said why (an ACP error reply,
                // such as OpenCode's "Model is unavailable."), show its words: the generic
                // sentence alone leaves the user nothing to act on.
                if case .rpcError(let rpc)? = error as? ACPTransportError,
                   !rpc.message.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                    reason = "\(strings.agentFailed) \(rpc.message)"
                } else {
                    reason = strings.agentFailed
                }
                replace(reply: reason, isError: true)
            }
            lastFailedPrompt = messages.last(where: { $0.role == .user })?.text
        }
        if !isCustomCommand && lastTurnWasPersistent {
            let source: AgentLiveFailure.Source
            if let turnFailure {
                switch turnFailure.kind {
                case .helperCrashed: source = .helperCrash
                case .agentCrashed: source = .claudeCrash
                case .exited: source = turnStartedPrompt ? .interrupted : .generic
                default: source = .generic
                }
            } else {
                source = turnStartedPrompt ? .interrupted : .generic
            }
            lastLiveFailure = AgentLiveFailure(
                message: reason,
                detail: turnFailure?.detail,
                source: source,
                isLocked: isConnectionLockedAfterFailures,
                restartFailureCount: consecutiveRestartFailures,
                signInMethods: turnFailure?.kind == .auth ? (turnFailure?.signInMethods ?? []) : [],
                needsSignIn: turnFailure?.kind == .auth
            )
        } else {
            lastLiveFailure = nil
        }
        replyID = nil
        // A turn that could not start is a failed turn to the host, in
        // the bubble's words: with the chat out of sight the bubble is
        // seen by nobody, and the app would otherwise say nothing.
        report(VitruvianCodeTurnNotice(providerName: providerName, text: "", failed: true, endedCleanly: false,
                                    failureDetail: reason))
    }

    private func failTurnBeforeLaunch(reason: String) {
        connection = nil
        isRunning = false
        expirePendingQuestionCards()
        refreshPendingApproval()
        stopTranscriptFollower()
        elapsedTimer?.invalidate()
        elapsedTimer = nil
        reportedError = true
        reportedErrorText = reason
        replace(reply: reason, isError: true)
        lastFailedPrompt = messages.last(where: { $0.role == .user })?.text
        if let lastTurnConfiguration {
            recordLiveStartFailure(reason: reason, prompt: lastFailedPrompt, configuration: lastTurnConfiguration)
        }
        replyID = nil
        report(VitruvianCodeTurnNotice(providerName: providerName, text: "", failed: true, endedCleanly: false,
                                    failureDetail: reason))
    }

    /// A start that fails before any connection is made (the program is not
    /// installed, the worktree could not be made) is still a failed live
    /// start: it sets `lastLiveFailure`, so the chat shows the error card
    /// with Retry and "Use command line for this chat". A command-line chat
    /// keeps the plain failed-turn bar.
    private func recordLiveStartFailure(reason: String, prompt: String?, configuration: VitruvianCodeConfiguration) {
        let kind = effectiveConnectionKind(for: configuration.activeProvider) ?? .commandLine
        guard kind != .commandLine else {
            lastLiveFailure = nil
            return
        }
        if let prompt { lastFailedPrompt = prompt }
        lastLiveFailure = AgentLiveFailure(
            message: reason,
            source: .generic,
            isLocked: isConnectionLockedAfterFailures,
            restartFailureCount: consecutiveRestartFailures
        )
    }

    /// Ends the turn in flight; what arrived so far stays.
    public func stop() {
        guard isRunning else { return }
        stoppedByUser = true
        stopTranscriptFollower()
        elapsedTimer?.invalidate()
        elapsedTimer = nil
        // The agent is told to cancel, which cancels whatever it is still
        // waiting on, so no card may look answerable after Stop: pending
        // approvals read as denied and pending questions as expired.
        cancelPendingApprovalCards()
        if let active = connection {
            if let immediate = active as? any _ImmediateAgentConnection {
                immediate.cancelImmediateTurn()
            } else {
                Task { @MainActor in
                    await active.cancel()
                }
            }
        }
        refreshPendingApproval()
        if awaitingModel {
            // The agent has not started, so nothing will report an exit:
            // the turn ends here, as a stopped one. The model's name, when
            // it arrives, finds nothing waiting for it.
            awaitingModel = false
            agentDidExit(0, turn: turn)
        }
        if awaitingWorktree {
            awaitingWorktree = false
            agentDidExit(0, turn: turn)
        }
    }

    /// Closes whatever is being edited in place in the chat: the model's
    /// name, which is the only such editor. True when one was open. The
    /// view's editor goes with `isEditingModel`; what was typed in it is
    /// not saved.
    @discardableResult
    public func cancelInlineEditing() -> Bool {
        guard isEditingModel || renamingSessionID != nil || activeADEPanel != nil else { return false }
        isEditingModel = false
        renamingSessionID = nil
        activeADEPanel = nil
        return true
    }

    /// Esc, pressed in a window that shows this chat. The chat's own part
    /// of the key is done here, as `VitruvianCodeEscapeKey` decides it: an
    /// open editor is closed, or else the reply arriving in the
    /// conversation on show is stopped. `.dismiss` comes back when there
    /// was neither, and the key is then the window's.
    ///
    /// `stoppingReply` is false for a window whose Esc never stops a reply:
    /// it closes, and the reply goes on arriving.
    public func pressEscape(stoppingReply: Bool) -> VitruvianCodeEscapeKey.Action {
        let action = VitruvianCodeEscapeKey.action(
            inlineEditorOpen: isEditingModel || renamingSessionID != nil || activeADEPanel != nil,
            replyToStop: stoppingReply && mode == .chat && isRunning,
            panelOpen: mcpStatusPanel != nil,
            suggestionsOpen: !matchingSlashCommands.isEmpty || !matchingWorkspaceFiles.isEmpty,
            sessionsOpen: mode == .sessions)
        switch action {
        case .closeInlineEditor: cancelInlineEditing()
        case .closePanel: closeMCPStatus()
        case .closeSuggestions:
            suggestionsHiddenFor = draft
            if sessionsHoldSuggestions { closeSessions() }
        case .closeSessions: closeSessions()
        case .stopReply: stop()
        case .dismiss: break
        }
        return action
    }

    // MARK: - MCP status

    /// Which agent's MCP servers this chat's panel shows, or nil when it has none (a
    /// command-line chat): the control is hidden then.
    public func mcpStatusAgent(configuration: VitruvianCodeConfiguration) -> AgentMCPStatusAgent? {
        let provider = effectiveProvider(for: configuration.activeProvider)
        return AgentMCPStatusAgent.of(provider, kind: provider.connection)
    }

    /// Opens the panel and reads the agent's servers.
    public func openMCPStatus(configuration: VitruvianCodeConfiguration) async {
        guard let agent = mcpStatusAgent(configuration: configuration) else { return }
        mcpStatusPanel = AgentMCPStatusPanel(agent: agent, isLoading: true)
        await refreshMCPStatus(configuration: configuration)
    }

    public func closeMCPStatus() {
        mcpStatusPanel = nil
    }

    /// Reads the agent's servers again into the open panel. Claude reports them for its live
    /// session (`_vitruvian/mcpStatus`); agy reports none over ACP, so its own config file is
    /// read, read-only.
    public func refreshMCPStatus(configuration: VitruvianCodeConfiguration) async {
        guard mcpStatusPanel != nil else { return }
        guard let agent = mcpStatusAgent(configuration: configuration) else {
            mcpStatusPanel = nil
            return
        }
        var panel = AgentMCPStatusPanel(agent: agent, servers: mcpStatusPanel?.servers ?? [], isLoading: true)
        mcpStatusPanel = panel
        switch agent {
        case .agy:
            panel.servers = AgentMCPStatusReader.agyRows(
                geminiHome: (environment.home as NSString).appendingPathComponent(".gemini"),
                fileExists: environment.fileExists,
                readFile: environment.readFile
            )
        case .claude:
            if let reporter = liveConnection as? any AgentMCPStatusReporting, liveConnection?.isConnected == true {
                do {
                    let statuses = try await reporter.mcpStatus()
                    panel.servers = AgentMCPStatusReader.rows(
                        fromClaude: statuses,
                        workingDirectory: liveConnectionDirectory ?? workingDirectory(for: configuration),
                        home: environment.home,
                        configDirectory: configuration.activeProvider.claudeConfigDirectory
                            ?? environment.processEnvironment[ClaudeSDKSupport.configDirectoryKey]
                    )
                } catch {
                    panel.servers = []
                    panel.problem = .failed(error.localizedDescription)
                }
            } else {
                panel.servers = []
                panel.problem = .notConnected
            }
        }
        panel.isLoading = false
        // Closed while it was reading: stay closed.
        guard mcpStatusPanel != nil else { return }
        mcpStatusPanel = panel
    }

    public func newChat() {
        // A turn still waiting for its model is dropped, not ended.
        awaitingModel = false
        awaitingWorktree = false
        resetLiveConnectionState()
        stopTranscriptFollower()
        activeSubagents = []
        turn += 1
        connection = nil
        isRunning = false
        hasPendingApproval = false
        activity = nil
        replyID = nil
        conversationID = nil
        resumedDirectory = nil
        clearChatModesForNewChat()
        clearChatConnectionOverrideForNewChat()
        sessionAllowedTools = []
        sessionTitle = nil
        isResumed = false
        lastFailedPrompt = nil
        cliSlashCommands = []
        agentSlashCommands = []
        pickedMentions = []
        liveConfigOptionError = nil
        isUpdatingLiveConfigOption = false
        liveState.reset()
        compactionChipDismissed = false
        lastLiveFailure = nil
        rememberedConfigChoices = [:]
        lastTurnProviderID = nil
        lastTurnConnectionKind = nil
        lastTurnWasPersistent = false
        resetHandoffHistory()
        elapsedTimer?.invalidate()
        elapsedTimer = nil
        elapsedSeconds = 0
        messages = []
        mode = .compact
        diffReviewGeneration &+= 1
        diffReviewTask?.cancel()
        diffReviewTask = nil
        resetComposerExtras()
    }

    /// Stops any live persistent connection held open by this chat (new chat, switch chat, window close, quit, idle).
    /// Pass `keepingWorktree: true` for idle shutdowns and mid-chat connection switches so the next prompt keeps the
    /// chat's worktree; new chat, switching chats, and closing/quitting pass `false` to clear it.
    public func stopConnection(keepingWorktree: Bool = false) {
        cancelIdleConnectionShutdown()
        stop()
        markTurnFinishedEventReceived()
        cancelPendingApprovalCards()
        if !keepingWorktree {
            liveWorktreePath = nil
        }

        var toStop: [any AgentConnection] = []
        var seenIDs = Set<ObjectIdentifier>()
        for candidate in [liveConnection as (any AgentConnection)?, connection] {
            guard let candidate else { continue }
            if candidate is any _ImmediateAgentConnection {
                // `stop()` above already cancelled any running immediate turn synchronously;
                // keep `_ImmediateAgentConnection` inline so synchronous callers and test rigs
                // never outlive their stack frame inside an async teardown task.
                continue
            }
            let oid = ObjectIdentifier(candidate as AnyObject)
            if seenIDs.insert(oid).inserted {
                toStop.append(candidate)
            }
        }
        liveConnection = nil
        connection = nil
        liveConnectionProviderID = nil
        liveConnectionKind = nil
        liveConnectionOllamaModel = nil
        liveConnectionWorktree = nil
        liveConnectionDirectory = nil
        liveEventDrainTask?.cancel()
        liveEventDrainTask = nil

        guard !toStop.isEmpty else {
            if isRunning {
                isRunning = false
                elapsedTimer?.invalidate()
                elapsedTimer = nil
                turn += 1
            }
            return
        }
        let token = UUID()
        let stopTask = Task { @MainActor [weak self] in
            for conn in toStop {
                await conn.stop()
            }
            self?.pendingConnectionStops.removeValue(forKey: token)
        }
        pendingConnectionStops[token] = stopTask
    }

    /// Stops every active/live connection and awaits completion of all pending `stop()` teardowns.
    public func stopAll() async {
        stopConnection(keepingWorktree: false)
        while !pendingConnectionStops.isEmpty {
            let tasks = Array(pendingConnectionStops.values)
            for task in tasks {
                await task.value
            }
        }
    }

    /// Tears down the open connection and clears any failed-restart lockout (e.g. on New Chat or connection change).
    public func resetLiveConnectionState(
        keepingWorktree: Bool = false,
        clearingSlashCommands: Bool = false
    ) {
        stopConnection(keepingWorktree: keepingWorktree)
        lastLaunchDirectory = nil
        if clearingSlashCommands {
            cliSlashCommands = []
            agentSlashCommands = []
        }
        liveConfigOptionError = nil
        isUpdatingLiveConfigOption = false
        lastLiveFailure = nil
        consecutiveRestartFailures = 0
        isConnectionLockedAfterFailures = false
        lastRestartFailureMessage = nil
    }

    private func resetHandoffHistory() {
        handoffRuns = []
        resumableSessionIDs = []
        pendingHandoff = nil
        handoffThreadID = nil
        handoffNoticeIDs = []
    }

    /// Records this turn and plans a switch of agent the way T3 Code's `Orchestrator.ts` does:
    /// an agent that has answered in this chat before resumes its own session and is owed the
    /// turns since (`delta_since_target_last_seen`); one new to the chat starts a new session
    /// and is owed every earlier turn (`full_thread_summary`). True when a new session starts.
    private func beginHandoffRun(providerID: UUID) -> Bool {
        var startsFresh = false
        if let lastSeen = handoffRuns.last(where: \.seen), lastSeen.providerID != providerID {
            if let target = handoffRuns.last(where: { $0.providerID == providerID && $0.seen }),
               let session = target.sessionID {
                pendingHandoff = PendingHandoff(providerID: providerID, strategy: .deltaSinceTargetLastSeen,
                                                sinceOrdinal: target.ordinal)
                conversationID = session
                resumableSessionIDs.insert(session)
                liveState.reset()
            } else {
                pendingHandoff = PendingHandoff(providerID: providerID, strategy: .fullThreadSummary, sinceOrdinal: 0)
                startsFresh = true
            }
        } else if pendingHandoff?.providerID != providerID {
            pendingHandoff = nil
        }
        handoffRuns.append(HandoffRun(ordinal: (handoffRuns.last?.ordinal ?? 0) + 1, providerID: providerID,
                                      userMessageID: messages.last(where: { $0.role == .user })?.id))
        return startsFresh
    }

    /// What `handoffPrompt` did with the context owed to this turn's agent.
    private enum HandoffDelivery { case none, carried, deferred }

    /// The prompt this turn sends: the user's text, with the context owed to its agent ahead of it
    /// (`withInlineContext`). An agent command (`/…`) goes as typed and the context waits for the
    /// next prompt, as T3 Code defers it for compaction and goal commands. History that would not
    /// fit this turn's budget stays owed (T3 Code's `ContextHandoffBudgetError`).
    private func handoffPrompt(_ text: String, attachments: [VitruvianCodeAttachment],
                               freshSession: Bool) -> (text: String, delivery: HandoffDelivery) {
        guard var pending = pendingHandoff, let index = handoffRuns.indices.last,
              handoffRuns[index].providerID == pending.providerID else { return (text, .none) }
        if text.hasPrefix("/") { return (text, .deferred) }
        // A new session remembers nothing, so it gets the whole chat whatever was planned.
        if freshSession { pending = PendingHandoff(providerID: pending.providerID, strategy: .fullThreadSummary, sinceOrdinal: 0) }
        let run = handoffRuns[index]
        let rows = handoffSourceRows(before: run)
        let owed = pending.strategy == .fullThreadSummary ? rows : rows.filter { ($0.runOrdinal ?? 0) > pending.sinceOrdinal }
        let threadID = handoffThreadID ?? conversationID ?? "chat"
        let items = AgentContextHandoff.historicalMessages(owed, threadID: threadID)
        guard !items.isEmpty else {
            pendingHandoff = nil
            return (text, .none)
        }
        // A returning agent's own session already holds its earlier turns: T3 Code takes the
        // session's reported usage, else counts the rows it accepted (`nativeContextEstimate`).
        var nativeEstimate = 0
        var window: Int?
        if pending.strategy == .deltaSinceTargetLastSeen {
            let agentRuns = Set(handoffRuns.filter { $0.providerID == run.providerID }.map(\.ordinal))
            let agentRows = rows.filter { $0.runOrdinal.map(agentRuns.contains) ?? false }
            if let usage = agentRows.last(where: { $0.message.contextUsage != nil })?.message.contextUsage {
                nativeEstimate = usage.inputTokens + usage.cachedTokens + usage.outputTokens
                window = usage.contextWindow > 0 ? usage.contextWindow : nil
            } else {
                nativeEstimate = AgentContextHandoff.historicalMessages(agentRows, threadID: threadID)
                    .reduce(0) { $0 + $1.text.utf8.count }
            }
        }
        let ordinals = items.compactMap(\.runOrdinal)
        let covered = (ordinals.min() ?? 1)...max(ordinals.max() ?? 1, ordinals.min() ?? 1)
        guard let prompt = AgentContextHandoff.prompt(
            strategy: pending.strategy, threadID: threadID, runs: covered, items: items, userText: text,
            attachments: attachments, nativeContextEstimate: nativeEstimate,
            modelContextWindow: window) else { return (text, .none) }
        handoffRuns[index].carriedContext = true
        return (prompt, .carried)
    }

    /// The chat's rows before `run`'s own prompt, each with the turn it belongs to; the app's
    /// notices are left out, and rows from before the first turn sent here (a reopened chat's
    /// transcript) have no turn, so they render as imported.
    private func handoffSourceRows(before run: HandoffRun) -> [AgentContextHandoff.SourceRow] {
        var runByMessage: [UUID: HandoffRun] = [:]
        for candidate in handoffRuns where candidate.ordinal < run.ordinal {
            if let id = candidate.userMessageID { runByMessage[id] = candidate }
        }
        var current: HandoffRun?
        var rows: [AgentContextHandoff.SourceRow] = []
        for message in messages {
            if let id = run.userMessageID, message.id == id { break }
            if let owner = runByMessage[message.id] { current = owner }
            if handoffNoticeIDs.contains(message.id) { continue }
            rows.append(AgentContextHandoff.SourceRow(message: message, runOrdinal: current?.ordinal,
                                                      agentSessionID: current?.sessionID))
        }
        return rows
    }

    /// The current turn runs in the agent's session `id`.
    private func recordHandoffSession(_ id: String) {
        guard let index = handoffRuns.indices.last else { return }
        if handoffRuns[index].sessionID == nil { handoffRuns[index].sessionID = id }
        if handoffThreadID == nil { handoffThreadID = id }
    }

    /// The agent answered the current turn's prompt: it has now seen the chat, and context the
    /// prompt carried is delivered (T3 Code marks a handoff delivered only once the prompt is
    /// taken, and keeps it owed when the prompt is refused).
    private func markHandoffRunReachedAgent() {
        // A live connection's events are not tied to a turn: one that arrives before this turn's
        // prompt went out belongs to an earlier prompt, not to this one.
        if lastTurnWasPersistent && !turnStartedPrompt { return }
        // The agent answered in this session, so it has one to resume.
        if let conversationID, !conversationID.isEmpty { resumableSessionIDs.insert(conversationID) }
        guard let index = handoffRuns.indices.last, !handoffRuns[index].reachedAgent else { return }
        handoffRuns[index].reachedAgent = true
        if handoffRuns[index].carriedContext, pendingHandoff?.providerID == handoffRuns[index].providerID {
            pendingHandoff = nil
        }
    }

    /// The session a new connection should resume: the chat's, once it is known to exist.
    private var resumableConversationID: String? {
        guard let conversationID, !conversationID.isEmpty,
              resumableSessionIDs.contains(conversationID) else { return nil }
        return conversationID
    }

    /// Takes in the session a connection started for a turn that asked to resume `requested`.
    /// The same ID back means the agent reopened it. Any other means the agent could not, and
    /// started a new session in its place (`ACPConnection`'s `resume_failed` fallback, after
    /// T3 Code's `ProviderTurnStartService.ts`): the chat says so once, and, as on a switch to an
    /// agent new to the chat, the new session is handed the chat so far. Returns the prompt to
    /// send in place of the one built before the session was known, or nil to keep it.
    private func takeStartedSession(_ started: String, requested: String?, text: String,
                                    attachments: [VitruvianCodeAttachment], providerID: UUID) -> String? {
        guard let requested, !requested.isEmpty, !started.isEmpty else { return nil }
        guard started != requested else {
            resumableSessionIDs.insert(started)
            return nil
        }
        resumableSessionIDs.remove(requested)
        liveState.reset()
        if let index = handoffRuns.indices.last, handoffRuns[index].providerID == providerID {
            handoffRuns[index].carriedContext = false
            pendingHandoff = PendingHandoff(providerID: providerID, strategy: .fullThreadSummary, sinceOrdinal: 0)
        }
        let handoff = handoffPrompt(text, attachments: attachments, freshSession: true)
        insertFreshSessionNotice(handoff.delivery == .none
            ? strings.worktreeFreshSessionNotice : strings.agentSwitchHandoffNotice)
        return handoff.text
    }

    private func insertFreshSessionNotice(_ text: String) {
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return }
        let notice = VitruvianCodeChatMessage(role: .agent, text: trimmed, createdAt: Date())
        handoffNoticeIDs.insert(notice.id)
        if let replyID, let replyIdx = messages.firstIndex(where: { $0.id == replyID }) {
            let insertIndex = (replyIdx > 0 && messages[replyIdx - 1].role == .user) ? replyIdx - 1 : replyIdx
            messages.insert(notice, at: insertIndex)
        } else {
            messages.append(notice)
        }
    }

    private func discardLiveConnection(_ target: (any PersistentAgentConnection)?) {
        if let target, let existing = liveConnection, existing !== target {
            return
        }
        liveConnection = nil
        liveConnectionProviderID = nil
        liveConnectionKind = nil
        liveConnectionOllamaModel = nil
        liveConnectionWorktree = nil
        liveConnectionDirectory = nil
        liveEventDrainTask = nil
    }

    private func retireLiveConnection() {
        guard let old = liveConnection else { return }
        let drainTask = liveEventDrainTask
        discardLiveConnection(old)
        drainTask?.cancel()
        let token = UUID()
        let stopTask = Task { @MainActor [weak self] in
            await old.stop()
            self?.pendingConnectionStops.removeValue(forKey: token)
        }
        pendingConnectionStops[token] = stopTask
    }

    /// Puts an idle chat's agent to sleep: after `idleConnectionTimeout` with no turn running, the
    /// agent is stopped, and the next prompt resumes its session. Stopping it must not lose work:
    /// while a subagent it started is still at work the agent stays up, and the check comes round
    /// after another timeout, at most `maxIdleStopDeferrals` times.
    private func scheduleIdleConnectionShutdown(deferring: Bool = false) {
        cancelIdleConnectionShutdown()
        if !deferring { idleStopDeferrals = 0 }
        guard liveConnection != nil, !isRunning, idleConnectionTimeout > 0 else { return }
        let nanos = UInt64(max(1_000_000, idleConnectionTimeout * 1_000_000_000))
        idleShutdownTask = Task { @MainActor [weak self] in
            try? await Task.sleep(nanoseconds: nanos)
            guard !Task.isCancelled, let self, !self.isRunning, self.liveConnection != nil else { return }
            if self.hasSubagentAtWork, self.idleStopDeferrals < self.maxIdleStopDeferrals {
                self.idleStopDeferrals += 1
                self.scheduleIdleConnectionShutdown(deferring: true)
                return
            }
            self.stopConnection(keepingWorktree: true)
        }
    }

    /// A subagent this chat started is still running, so stopping the idle agent would lose its
    /// work. A turn still running and an approval it waits on are covered already: the timer only
    /// runs between turns.
    private var hasSubagentAtWork: Bool {
        activeSubagents.contains(where: \.isRunning)
    }

    private func cancelIdleConnectionShutdown() {
        idleShutdownTask?.cancel()
        idleShutdownTask = nil
    }

    private func markTurnFinishedEventReceived() {
        hasReceivedTurnFinishedEvent = true
        let waiters = turnFinishedWaiters
        turnFinishedWaiters.removeAll()
        for waiter in waiters {
            waiter.resume()
        }
    }

    private func waitForTurnFinishedEvent() async {
        if hasReceivedTurnFinishedEvent { return }
        await withCheckedContinuation { continuation in
            if hasReceivedTurnFinishedEvent {
                continuation.resume()
            } else {
                turnFinishedWaiters.append(continuation)
            }
        }
    }

    private func cancelPendingApprovalCards() {
        awaitingAnswers = []
        var changed = false
        for index in messages.indices where messages[index].approvalRequest?.status == .pending {
            messages[index].approvalRequest?.status = .denied
            changed = true
        }
        for index in messages.indices where messages[index].questionStatus == .pending {
            messages[index].questionStatus = .expired
            changed = true
        }
        if changed {
            refreshPendingApproval()
        }
    }

    private func expirePendingQuestionCards() {
        var changed = false
        for index in messages.indices where messages[index].questionStatus == .pending {
            messages[index].questionStatus = .expired
            if let reqID = messages[index].question?.requestID {
                awaitingAnswers.remove(reqID)
            }
            changed = true
        }
        if changed {
            refreshPendingApproval()
        }
    }

    /// What belonged to the conversation that was open: a prompt waiting
    /// for it, a fork of it, the undo of its last turn. Attachments are the
    /// composer's, not the conversation's, and stay.
    private func resetComposerExtras() {
        queuedPrompt = nil
        forkNextTurn = false
        pickedMentions = []
        undoCheckpoint = nil
        undoCheckpointDirectory = nil
        checkpointTimeline.clear()
    }

    /// The person picked a folder: it wins over the one a reopened
    /// conversation ran in, even when it is the folder already set.
    public func forgetResumedFolder() {
        resumedDirectory = nil
    }

    /// The bot's folder setting, `~` expanded; home when unset or gone. A
    /// reopened conversation keeps the folder it ran in until the setting
    /// changes.
    public func workingDirectory(for configuration: VitruvianCodeConfiguration) -> String {
        if let resumed = resumedDirectory, resumed.configured == configuration.workingDirectory {
            return resumed.path
        }
        let configured = configuration.workingDirectory.trimmingCharacters(in: .whitespaces)
        guard !configured.isEmpty else { return environment.home }
        let expanded = VitruvianCodeSupport.botDirectory(configured: configured, home: environment.home)
        return environment.fileExists(expanded) ? expanded : environment.home
    }

    /// The folder for recent sessions: empty when unset so all workspaces match.
    public func sessionsDirectory(for configuration: VitruvianCodeConfiguration) -> String {
        let configured = configuration.workingDirectory.trimmingCharacters(in: .whitespaces)
        guard !configured.isEmpty else { return "" }
        let expanded = VitruvianCodeSupport.botDirectory(configured: configured, home: environment.home)
        return environment.fileExists(expanded) ? expanded : ""
    }

    // MARK: - Stream

    private func refreshPendingApproval() {
        let pending = isRunning && messages.contains {
            $0.approvalRequest?.status == .pending || $0.questionStatus == .pending
        }
        if hasPendingApproval != pending {
            hasPendingApproval = pending
        }
    }

    private func finishThinkingIfNeeded() {
        guard let started = thinkingStartedAt, let idx = replyIndex() else { return }
        if messages[idx].thinkingDurationMs == nil {
            messages[idx].thinkingDurationMs = max(1, Int(Date().timeIntervalSince(started) * 1000))
        }
        thinkingStartedAt = nil
    }

    private func handle(event: AgentEvent) {
        switch event {
        case .text, .tool, .toolStep, .thinking, .approval, .question, .planReplaced:
            markHandoffRunReachedAgent()
        default:
            break
        }
        switch event {
        case .started(let id):
            if let id { assignConversationID(id) }
        case .text(let delta):
            activity = nil
            appendToReply(delta)
        case .tool(let name, let done):
            finishThinkingIfNeeded()
            activity = done ? nil : name
            if done { currentToolCalls += 1 }
            if let replyID, let idx = messages.firstIndex(where: { $0.id == replyID }) {
                messages[idx].toolCalls = currentToolCalls
            }
        case .approval(var req):
            finishThinkingIfNeeded()
            if let requestID = req.requestID {
                guard !turnInputClosed else { break }
                awaitingAnswers.insert(requestID)
                if sessionAllowedTools.contains(req.toolName) {
                    // Allowed for the session already: answered at once,
                    // and shown as such rather than asked again.
                    req.status = .sessionAllowed
                    if !req.options.isEmpty {
                        req.chosenOptionID = (req.options.first(where: { $0.kind == .allowAlways })
                            ?? req.options.first(where: { $0.kind == .allowOnce }))?.id
                    }
                    answer(req, decision: .sessionAllowed)
                }
            }
            activity = strings.usingTool(req.toolName)
            currentToolCalls += 1
            if let replyID, let idx = messages.firstIndex(where: { $0.id == replyID }) {
                if (messages[idx].approvalRequest?.status == .pending && messages[idx].approvalRequest?.id != req.id)
                    || messages[idx].question != nil {
                    // Parallel tool calls ask together; a card still
                    // waiting or holding a question is kept, and this one gets its own bubble.
                    let nextMsg = VitruvianCodeChatMessage(role: .agent, text: "", toolCalls: currentToolCalls,
                                                        modelName: messages[idx].modelName, approvalRequest: req,
                                                        createdAt: Date())
                    messages.append(nextMsg)
                    self.replyID = nextMsg.id
                } else {
                    messages[idx].approvalRequest = req
                    messages[idx].toolCalls = currentToolCalls
                }
            } else {
                let msg = VitruvianCodeChatMessage(role: .agent, text: "", toolCalls: currentToolCalls, approvalRequest: req,
                                            createdAt: Date())
                messages.append(msg)
                replyID = msg.id
            }
            refreshPendingApproval()
            guard req.status == .pending else { break }
            let approvalNotice = VitruvianCodeTurnNotice(
                providerName: providerName,
                text: "\(req.toolName): \(req.commandOrPath)",
                failed: false,
                endedCleanly: false
            )
            inboxCenter.recordApprovalNeeded(
                approvalNotice,
                sessionID: conversationID,
                worktreeName: worktreeMode ? "worktree" : nil
            )
            host.turnNeedsApproval(approvalNotice)
        case .toolStep(let step):
            finishThinkingIfNeeded()
            activity = step.isFinished ? nil : step.title
            guard let idx = replyIndex() else { break }
            var steps = messages[idx].toolSteps ?? []
            let mergedStep: VitruvianCodeToolStep
            if let existing = steps.firstIndex(where: { $0.id == step.id }) {
                mergedStep = steps[existing].merging(with: step)
                steps[existing] = mergedStep
            } else {
                mergedStep = step
                steps.append(step)
                currentToolCalls += 1
                messages[idx].toolCalls = currentToolCalls
            }
            messages[idx].toolSteps = steps
            if activeADEPanel == .diffReview,
               mergedStep.isFinished,
               !mergedStep.isError,
               !mergedStep.diffs.isEmpty,
               let config = lastTurnConfiguration ?? engine?.configuration {
                refreshDiffReview(configuration: config)
            }
        case .toolStepResult(let id, let output, let isError):
            activity = nil
            guard let idx = replyIndex(),
                  var steps = messages[idx].toolSteps,
                  let at = steps.firstIndex(where: { $0.id == id }) else { break }
            let startIndex = messages.lastIndex(where: { $0.role == .user }).map { messages.index(after: $0) } ?? messages.startIndex
            let wasDenied = messages[startIndex...].contains { msg in
                msg.role == .agent && msg.approvalRequest?.id == id && msg.approvalRequest?.status == .denied
            }
            let effectiveIsError = isError || wasDenied
            steps[at].isFinished = true
            steps[at].output = output ?? steps[at].output
            steps[at].isError = effectiveIsError
            if steps[at].a2uiSurfaces.isEmpty,
               let out = output,
               let surface = VitruvianA2UICatalog.parseSurface(from: out) {
                steps[at].a2uiSurfaces = [surface]
            }
            messages[idx].toolSteps = steps
            if activeADEPanel == .diffReview,
               !effectiveIsError,
               !steps[at].diffs.isEmpty,
               let config = lastTurnConfiguration ?? engine?.configuration {
                refreshDiffReview(configuration: config)
            }
        case .slashCommands(let names):
            cliSlashCommands = names
            agentSlashCommands = []
        case .availableCommands(let commands):
            agentSlashCommands = commands
            cliSlashCommands = commands.map(\.name)
        case .thinking(let delta):
            if thinkingStartedAt == nil { thinkingStartedAt = Date() }
            guard let idx = replyIndex() else { break }
            messages[idx].thinkingText = (messages[idx].thinkingText ?? "") + delta
        case .thinkingTokens(let count):
            guard let idx = replyIndex() else { break }
            messages[idx].thinkingTokens = count
        case .contextUsage(let usage):
            turnReportedContext = true
            if let replyID, let idx = messages.firstIndex(where: { $0.id == replyID }) {
                messages[idx].contextUsage = resolvedContext(usage, at: idx)
            }
        case .finished(let status, let response, let error, let id, let metrics):
            finishThinkingIfNeeded()
            activity = nil
            // Claude Code reading stream-json waits for another message
            // until its input ends; the turn is over, so it is ended.
            turnInputClosed = true
            awaitingAnswers = []
            expirePendingQuestionCards()
            if let id { assignConversationID(id) }
            if let conversationID { recordHandoffSession(conversationID) }
            if error == nil { markHandoffRunReachedAgent() }
            if let response, currentReplyText.isEmpty { appendToReply(response) }
            if let replyID, let idx = messages.firstIndex(where: { $0.id == replyID }) {
                if let metrics {
                    messages[idx].durationMs = metrics.durationMs
                    messages[idx].inputTokens = metrics.inputTokens
                    messages[idx].outputTokens = metrics.outputTokens
                    messages[idx].cachedTokens = metrics.cachedTokens
                    messages[idx].numTurns = metrics.numTurns
                    messages[idx].totalCostUSD = metrics.totalCostUSD
                    if let fromResult = metrics.contextUsage {
                        // A result summed over several steps gives only their
                        // average; the latest step's own count, when one came,
                        // is the truer one, and only the window is taken.
                        let live = messages[idx].contextUsage
                        if turnReportedContext, let live, (metrics.numTurns ?? 1) > 1 {
                            if fromResult.contextWindow > 0 {
                                messages[idx].contextUsage = live.with(contextWindow: fromResult.contextWindow)
                            }
                        } else {
                            messages[idx].contextUsage = resolvedContext(fromResult, at: idx)
                        }
                    }
                }
                messages[idx].toolCalls = currentToolCalls
                if !(messages[idx].stopReason == "interrupted" && status == "error") {
                    messages[idx].stopReason = status
                }
            }
            if let error, !reportedError {
                reportedError = true
                reportedErrorText = error
                messages.append(VitruvianCodeChatMessage(role: .agent, text: error, isError: true, createdAt: Date()))
            }
        case .connectionFailed(let failure):
            finishThinkingIfNeeded()
            activity = nil
            turnInputClosed = true
            awaitingAnswers = []
            turnFailure = failure
            for index in messages.indices where messages[index].approvalRequest?.status == .pending {
                messages[index].approvalRequest?.status = .denied
            }
            expirePendingQuestionCards()
            refreshPendingApproval()
            // A turn the user stopped is never "interrupted" or crashed, whatever the connection does after.
            let isInterruptedMidTurn = isRunning && turnStartedPrompt && failure.kind.isCrash && !stoppedByUser
            if isInterruptedMidTurn, let idx = replyIndex() {
                messages[idx].stopReason = "interrupted"
            }
            let failureSource: AgentLiveFailure.Source
            switch failure.kind {
            case .helperCrashed: failureSource = .helperCrash
            case .agentCrashed: failureSource = .claudeCrash
            case .exited: failureSource = isInterruptedMidTurn ? .interrupted : .generic
            default: failureSource = .generic
            }
            if !stoppedByUser {
                lastLiveFailure = AgentLiveFailure(
                    message: failure.message,
                    detail: failure.detail,
                    source: failureSource,
                    isLocked: isConnectionLockedAfterFailures,
                    restartFailureCount: consecutiveRestartFailures,
                    signInMethods: failure.kind == .auth ? failure.signInMethods : [],
                    needsSignIn: failure.kind == .auth
                )
            }
            if !reportedError {
                reportedError = true
                reportedErrorText = failure.message
                messages.append(
                    VitruvianCodeChatMessage(role: .agent, text: failure.message, isError: true, createdAt: Date())
                )
            }
        case .subagent(let subagent, let started):
            if started {
                if let index = activeSubagents.firstIndex(where: { $0.id == subagent.id }) {
                    activeSubagents[index] = subagent
                } else {
                    activeSubagents.append(subagent)
                }
            } else {
                activeSubagents.removeAll { $0.id == subagent.id }
            }
        case .question(let question):
            finishThinkingIfNeeded()
            guard !turnInputClosed else { break }
            awaitingAnswers.insert(question.requestID)
            if let replyID, let idx = messages.firstIndex(where: { $0.id == replyID }) {
                if messages[idx].text.isEmpty && messages[idx].approvalRequest == nil && messages[idx].question == nil {
                    messages[idx].question = question
                    messages[idx].questionStatus = .pending
                } else {
                    let nextMsg = VitruvianCodeChatMessage(
                        role: .agent,
                        text: "",
                        modelName: messages[idx].modelName,
                        question: question,
                        questionStatus: .pending,
                        createdAt: Date()
                    )
                    messages.append(nextMsg)
                    self.replyID = nextMsg.id
                }
            } else {
                let msg = VitruvianCodeChatMessage(
                    role: .agent,
                    text: "",
                    question: question,
                    questionStatus: .pending,
                    createdAt: Date()
                )
                messages.append(msg)
                replyID = msg.id
            }
            refreshPendingApproval()
            let detail = question.title.flatMap {
                let trimmed = $0.trimmingCharacters(in: .whitespacesAndNewlines)
                return trimmed.isEmpty ? nil : "\(trimmed): \(question.message)"
            } ?? question.message
            let questionNotice = VitruvianCodeTurnNotice(
                providerName: providerName,
                text: detail,
                failed: false,
                endedCleanly: false
            )
            inboxCenter.recordApprovalNeeded(
                questionNotice,
                sessionID: conversationID,
                worktreeName: worktreeMode ? "worktree" : nil
            )
            host.turnNeedsApproval(questionNotice)
        case .compaction:
            liveState.apply(event)
            compactionChipDismissed = false
            if let latest = liveState.compaction {
                upsertCompactionMessage(latest)
            }
        case .usageLimit:
            turnReceivedUsageLimit = true
            liveState.apply(event)
        case .planReplaced,
             .configOptions,
             .notice,
             .sessionInfo:
            if case .sessionInfo(let title, let updatedAt) = event {
                applySessionInfoToList(title: title, updatedAt: updatedAt)
            }
            if case .configOptions(let options) = event {
                configOptionsEventCount += 1
                liveState.apply(.configOptions(shownConfigOptions(options)))
            } else {
                liveState.apply(event)
            }
        }
    }

    /// The live chat's settings as the chat shows them. An Ollama (claude) chat on the Agent SDK
    /// drops the helper's model choice: the SDK lists Claude's models, and the chat's model is the
    /// Ollama one picked from `ollama list` in the model menu (`OllamaClaude.withoutModelOption`).
    private func shownConfigOptions(_ options: [AgentConfigOption]) -> [AgentConfigOption] {
        liveConnectionOllamaModel == nil ? options : OllamaClaude.withoutModelOption(options)
    }

    /// Maps the interim Step 2b approval card buttons to ACP option IDs (`allow_once`, `allow_always`,
    /// `reject_once`), falling back to the nearest same-direction option or `.cancelled`.
    /// When `options` is empty (legacy Claude stream-json path), preserves `"allow"` / `"allow_always"`.
    public nonisolated static func approvalAnswer(
        for options: [AgentPermissionOption],
        decision: VitruvianCodeApprovalRequest.Status
    ) -> AgentAnswer {
        guard !options.isEmpty else {
            switch decision {
            case .pending, .denied:
                return .cancelled
            case .approved:
                return .option("allow")
            case .sessionAllowed:
                return .option("allow_always")
            }
        }
        switch decision {
        case .pending:
            return .cancelled
        case .approved:
            if let exact = options.first(where: { $0.kind == .allowOnce }) {
                return .option(exact.id)
            }
            if let nearest = options.first(where: { $0.kind == .allowAlways }) {
                return .option(nearest.id)
            }
            return .cancelled
        case .sessionAllowed:
            if let exact = options.first(where: { $0.kind == .allowAlways }) {
                return .option(exact.id)
            }
            if let nearest = options.first(where: { $0.kind == .allowOnce }) {
                return .option(nearest.id)
            }
            return .cancelled
        case .denied:
            if let exact = options.first(where: { $0.kind == .rejectOnce }) {
                return .option(exact.id)
            }
            if let nearest = options.first(where: { $0.kind == .rejectAlways }) {
                return .option(nearest.id)
            }
            return .cancelled
        }
    }

    /// Resolves an interactive tool execution approval request using a legacy button status.
    /// The decision is shown on the card; when the agent is waiting on it
    /// (Claude Code's `can_use_tool` or ACP `session/request_permission`), it is
    /// also sent back so the tool runs or is refused. Allow for Session also
    /// answers later requests for the same tool by itself.
    public func decideApproval(messageID: UUID, decision: VitruvianCodeApprovalRequest.Status) {
        guard decision != .pending,
              let idx = messages.firstIndex(where: { $0.id == messageID }),
              let request = messages[idx].approvalRequest,
              request.status == .pending else { return }
        messages[idx].approvalRequest?.status = decision
        if !request.options.isEmpty,
           case .option(let chosenID) = Self.approvalAnswer(for: request.options, decision: decision) {
            messages[idx].approvalRequest?.chosenOptionID = chosenID
        }
        if decision == .sessionAllowed { sessionAllowedTools.insert(request.toolName) }
        refreshPendingApproval()
        answer(request, decision: decision)
    }

    /// Resolves an interactive ACP approval request by selecting one of the agent's own permission options.
    public func decideApproval(messageID: UUID, optionID: String) {
        guard let idx = messages.firstIndex(where: { $0.id == messageID }),
              let request = messages[idx].approvalRequest,
              request.status == .pending,
              let option = request.options.first(where: { $0.id == optionID }) else { return }
        let status: VitruvianCodeApprovalRequest.Status
        switch option.kind {
        case .allowOnce:
            status = .approved
        case .allowAlways:
            status = .sessionAllowed
        case .rejectOnce, .rejectAlways:
            status = .denied
        }
        messages[idx].approvalRequest?.status = status
        messages[idx].approvalRequest?.chosenOptionID = option.id
        if status == .sessionAllowed {
            sessionAllowedTools.insert(request.toolName)
        }
        refreshPendingApproval()
        sendInteractionAnswer(requestID: request.requestID, choice: .option(option.id))
    }

    /// Submits the user's form or URL-consent response for a pending question card.
    public func answerQuestion(messageID: UUID, answers: [String: String]) {
        guard let idx = messages.firstIndex(where: { $0.id == messageID }),
              let question = messages[idx].question,
              messages[idx].questionStatus == .pending else { return }
        messages[idx].questionStatus = .answered(answers)
        refreshPendingApproval()
        let choice: AgentAnswer
        if question.url != nil {
            let raw = (answers["decision"] ?? answers["action"] ?? answers["url"] ?? answers.values.first ?? "")
                .trimmingCharacters(in: .whitespacesAndNewlines)
                .lowercased()
            let declined = raw == "decline" || raw == "reject" || raw == "deny" || raw == "false"
            choice = .option(declined ? "decline" : "accept")
        } else {
            choice = .form(answers)
        }
        sendInteractionAnswer(requestID: question.requestID, choice: choice)
    }

    /// Skips a pending question card and cancels the underlying agent request.
    public func skipQuestion(messageID: UUID) {
        guard let idx = messages.firstIndex(where: { $0.id == messageID }),
              let question = messages[idx].question,
              messages[idx].questionStatus == .pending else { return }
        messages[idx].questionStatus = .skipped
        refreshPendingApproval()
        sendInteractionAnswer(requestID: question.requestID, choice: .cancelled)
    }

    /// Sends a decision to the agent, once, if this turn's agent is the
    /// one waiting on it.
    private func answer(_ request: VitruvianCodeApprovalRequest, decision: VitruvianCodeApprovalRequest.Status) {
        let choice = Self.approvalAnswer(for: request.options, decision: decision)
        sendInteractionAnswer(requestID: request.requestID, choice: choice)
    }

    private func sendInteractionAnswer(requestID: String?, choice: AgentAnswer) {
        guard let requestID, awaitingAnswers.remove(requestID) != nil else { return }
        guard let active = connection ?? liveConnection else { return }
        if let immediate = active as? any _ImmediateAgentConnection {
            immediate.sendImmediateAnswer(requestID, choice)
        } else {
            Task { @MainActor in
                try? await active.answer(requestID, choice)
            }
        }
    }

    private func agentDidExit(_ status: Int32, turn current: Int) {
        guard current == turn else { return }
        finishThinkingIfNeeded()
        connection = nil
        isRunning = false
        expirePendingQuestionCards()
        refreshPendingApproval()
        recordCurrentTranscriptState()
        activity = nil
        elapsedTimer?.invalidate()
        elapsedTimer = nil
        let completedReply = currentReplyText
        let hadError = reportedError || (status != 0 && completedReply.isEmpty)
        let replyHasCard = replyID.flatMap { id in
            messages.first(where: { $0.id == id })
        }.map { $0.question != nil || $0.approvalRequest != nil } ?? false
        // True on the two paths below where nothing went wrong, which is
        // when the host plays its "done" sound.
        var endedCleanly = false
        // The words of the turn's error bubble, when it has one: what agy
        // said went wrong, or below, what is said for a bad exit. A turn
        // the user stopped before anything arrived has no such bubble.
        var failureDetail = reportedErrorText
        if stoppedByUser {
            if currentReplyText.isEmpty && !replyHasCard { replace(reply: strings.replyStopped, isError: false) }
        } else if currentReplyText.isEmpty {
            if reportedError {
                // agy said what went wrong in a bubble of its own.
                if turnStartedPrompt && lastTurnWasPersistent, let idx = replyIndex() {
                    messages[idx].stopReason = "interrupted"
                } else {
                    removeReply()
                }
                lastFailedPrompt = messages.last(where: { $0.role == .user })?.text
            } else if status != 0 {
                let detail = ([strings.agentFailed] + noise).joined(separator: "\n")
                replace(reply: detail, isError: true)
                failureDetail = detail
                lastFailedPrompt = messages.last(where: { $0.role == .user })?.text
            } else {
                if !replyHasCard {
                    let prompt = messages.last(where: { $0.role == .user })?.text ?? ""
                    replace(reply: isAgentCommand(prompt) ? strings.commandFinishedEmpty : strings.emptyReply,
                            isError: false)
                }
                endedCleanly = true
            }
        } else {
            if status != 0 || reportedError {
                lastFailedPrompt = messages.last(where: { $0.role == .user })?.text
            } else {
                endedCleanly = true
            }
        }
        if endedCleanly {
            // A turn finished in this session, so the agent has it to resume.
            if let conversationID, !conversationID.isEmpty { resumableSessionIDs.insert(conversationID) }
            lastLiveFailure = nil
            lastFailedPrompt = nil
            if !turnReceivedUsageLimit {
                liveState.clearUsageLimit()
            }
        } else if !lastTurnWasPersistent {
            lastLiveFailure = nil
        } else if hadError && !stoppedByUser && lastLiveFailure == nil {
            let reason = failureDetail ?? strings.agentFailed
            let source: AgentLiveFailure.Source
            if let turnFailure {
                switch turnFailure.kind {
                case .helperCrashed: source = .helperCrash
                case .agentCrashed: source = .claudeCrash
                case .exited: source = turnStartedPrompt ? .interrupted : .generic
                default: source = .generic
                }
            } else {
                source = .generic
            }
            lastLiveFailure = AgentLiveFailure(
                message: reason,
                detail: turnFailure?.detail,
                source: source,
                isLocked: isConnectionLockedAfterFailures,
                restartFailureCount: consecutiveRestartFailures,
                signInMethods: turnFailure?.kind == .auth ? (turnFailure?.signInMethods ?? []) : [],
                needsSignIn: turnFailure?.kind == .auth
            )
        }
        report(VitruvianCodeTurnNotice(providerName: providerName, text: completedReply,
                                    failed: hadError, endedCleanly: endedCleanly,
                                    failureDetail: hadError ? failureDetail : nil))
        elapsedSeconds = 0
        replyID = nil
        sendQueuedPrompt(afterCleanTurn: !stoppedByUser && !hadError && lastFailedPrompt == nil)
    }

    // MARK: - The queue

    /// Holds a prompt typed while a turn runs, to go as the next turn. A
    /// prompt already waiting is kept and this one goes under it, after a
    /// blank line: one turn carries both, and nothing typed is dropped.
    public func queue(_ prompt: String) {
        let text = prompt.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !text.isEmpty else { return }
        if let waiting = queuedPrompt, !waiting.isEmpty {
            queuedPrompt = waiting + "\n\n" + text
        } else {
            queuedPrompt = text
        }
    }

    /// Puts the waiting prompt back in the composer to be changed, ahead
    /// of anything typed there since.
    public func editQueuedPrompt() {
        guard let waiting = queuedPrompt else { return }
        queuedPrompt = nil
        let typed = draft.trimmingCharacters(in: .whitespacesAndNewlines)
        draft = typed.isEmpty ? waiting : waiting + "\n\n" + typed
        focusSerial += 1
    }

    /// Drops the waiting prompt.
    public func cancelQueuedPrompt() {
        queuedPrompt = nil
    }

    /// A turn ended. When it ended cleanly the waiting prompt goes now, with
    /// the settings and program of the turn that ended. A turn the user
    /// stopped, or one that failed, leaves it waiting, on show.
    private func sendQueuedPrompt(afterCleanTurn clean: Bool) {
        guard clean, !isRunning, let waiting = queuedPrompt,
              let configuration = lastTurnConfiguration else { return }
        queuedPrompt = nil
        send(waiting, configuration: configuration, agentPath: lastTurnAgentPath)
    }

    // MARK: - Undo Turn

    /// Undo Turn is offered after a turn that ran in a git repository, once
    /// it is over.
    public var canUndoLastTurn: Bool {
        undoCheckpoint != nil && !isRunning
    }

    /// Puts the working tree's files back as they were before the last
    /// turn. The conversation is kept as it was, and `note` is added to it
    /// as the agent's: the agent still remembers that turn, so the chat
    /// does not pretend it never happened. False, with nothing changed,
    /// when there is nothing to undo or git could not restore it.
    @discardableResult
    public func undoLastTurn(note: String) -> Bool {
        guard canUndoLastTurn, let checkpoint = undoCheckpoint, let directory = undoCheckpointDirectory,
              restoreCheckpoint(checkpoint, directory) else { return false }
        undoCheckpoint = nil
        undoCheckpointDirectory = nil
        if !note.isEmpty { messages.append(VitruvianCodeChatMessage(role: .agent, text: note, createdAt: Date())) }
        return true
    }

    /// A step's context use with its window filled in from the model the
    /// reply runs (or the settings name) and the provider.
    private func resolvedContext(_ usage: VitruvianCodeContextUsage, at index: Int) -> VitruvianCodeContextUsage {
        let provider = engine?.configuration.activeProvider ?? activeProvider ?? .antigravity
        let model = messages[index].modelName ?? engine?.configuration.model
        return usage.resolved(model: model, provider: provider)
    }

    /// How full the context window is: the latest reply that says so, or,
    /// for a conversation none has reported on yet (the first reply still
    /// arriving, a transcript without counts), an estimate from its length.
    /// Nil for an empty conversation.
    public func currentContextUsage(provider: VitruvianCodeCLIProvider, model: String?) -> VitruvianCodeContextUsage? {
        Self.contextUsage(of: messages, provider: provider, model: model)
    }

    public nonisolated static func contextUsage(of messages: [VitruvianCodeChatMessage], provider: VitruvianCodeCLIProvider,
                                                model: String?) -> VitruvianCodeContextUsage? {
        guard !messages.isEmpty else { return nil }
        let model = model.flatMap { $0.trimmingCharacters(in: .whitespaces).isEmpty ? nil : $0 }
        // The model the settings name may say more ("opus[1m]") than the
        // one the reply recorded, so it is asked first.
        if let reply = messages.last(where: { $0.contextUsage != nil }), let reported = reply.contextUsage {
            return reported.resolved(model: model ?? reply.modelName, provider: provider)
        }
        let characters = messages.reduce(0) { $0 + $1.text.count + ($1.thinkingText?.count ?? 0) }
        return .estimate(characters: characters,
                         contextWindow: VitruvianCodeContextUsage.defaultContextWindow(for: model, provider: provider))
    }

    /// The active provider as the engine names it; a session on its own
    /// has only the host's stand-in.
    private var providerName: String {
        engine?.configuration.activeProvider.name ?? strings.fallbackProviderName
    }

    private var currentReplyText: String {
        guard let replyID, let message = messages.first(where: { $0.id == replyID }) else { return "" }
        return message.text
    }

    /// The in-flight reply, created empty when a tool or thought comes first.
    private func replyIndex() -> Int? {
        if let replyID, let idx = messages.firstIndex(where: { $0.id == replyID }) { return idx }
        guard isRunning else { return nil }
        let msg = VitruvianCodeChatMessage(role: .agent, text: "", createdAt: Date())
        messages.append(msg)
        replyID = msg.id
        return messages.count - 1
    }

    private func appendToReply(_ text: String) {
        finishThinkingIfNeeded()
        guard let replyID, let index = messages.firstIndex(where: { $0.id == replyID }) else { return }
        if engine?.configuration.activeProvider.route == .opencode,
           !messages[index].text.isEmpty,
           !messages[index].text.hasSuffix("\n"),
           !text.hasPrefix("\n") {
            messages[index].text += "\n\n" + text
        } else {
            messages[index].text += text
        }
    }

    private func replace(reply text: String, isError: Bool) {
        guard let replyID, let index = messages.firstIndex(where: { $0.id == replyID }) else { return }
        messages[index].text = text
        messages[index].isError = isError
    }

    private func removeReply() {
        guard let replyID else { return }
        messages.removeAll { $0.id == replyID && $0.question == nil && $0.approvalRequest == nil }
    }
}

// MARK: - The composer: slash commands, attachments, @ mentions

/// What Return did with the composer's text (`submitDraft`).
public enum VitruvianCodeSubmitOutcome: Equatable {
    /// Nothing: the draft was empty.
    case nothing
    /// The draft went to the agent as a turn.
    case sent
    /// A turn is running: the draft waits for it (`queuedPrompt`).
    case queued
    /// A `/` command the chat runs itself.
    case command(VitruvianCodeSlashCommandResult)
}

/// Orca ADE panels that can be opened from the composer (`/race`, `/diff`, `/design`, `/jump`, etc.) or header menu.
public enum VitruvianCodeADEPanel: String, CaseIterable, Identifiable, Equatable, Sendable {
    case raceMode
    case diffReview
    case designMode
    case jumpPalette
    case inbox
    case tasks
    case accountsAndCatalog
    case automationsAndOrchestration
    case checkpoints
    case notes

    public var id: String { rawValue }

    public var title: String {
        switch self {
        case .raceMode: return "Multi-Agent Race Mode"
        case .diffReview: return "Annotated Diff Review"
        case .designMode: return "Design Mode Browser"
        case .jumpPalette: return "Quick Jump (⌘K)"
        case .inbox: return "Unified Agent Inbox & Fleet"
        case .tasks: return "GitHub & Linear Tasks"
        case .accountsAndCatalog: return "27 CLI Agents & Accounts"
        case .automationsAndOrchestration: return "Orchestration, Automations & Remote"
        case .checkpoints: return "Checkpoint Timeline & Attribution"
        case .notes: return "Workspace Notes (PLAN.md)"
        }
    }
}

/// What a built-in `/` command did (`runSlashCommand`).
public enum VitruvianCodeSlashCommandResult: Equatable {
    /// `/clear`: a new conversation.
    case newChat
    /// `/plan` and `/worktree`: the switch as it is now.
    case planMode(Bool)
    case worktreeMode(Bool)
    /// `/effort`: the effort now chosen.
    case effort(VitruvianCodeEffort)
    /// `/model` alone: the model's editor is open.
    case editModel
    /// `/model <name>`: that model is chosen.
    case model(String)
    /// `/cost`: the totals were added to the conversation.
    case cost(VitruvianCodeCostTotals)
    /// `/fork`: the next turn goes to a copy of the conversation.
    case forked
    /// `/fork` with no conversation yet: nothing to copy.
    case nothingToFork
    /// Opens one of the Orca ADE panels (`/race`, `/diff`, `/design`, `/jump`, `/inbox`, `/tasks`, `/agents`, `/checkpoints`, `/notes`, `/automations`, `/orchestrate`).
    case adePanel(VitruvianCodeADEPanel)
    /// Not the chat's own (`/compact`, or a command the CLI reported, or
    /// one nobody knows): the text was sent to the agent as the prompt, or
    /// queued behind the running turn.
    case sentToAgent(String)
}

/// The tokens and cost of a conversation so far, added up over its replies.
public struct VitruvianCodeCostTotals: Equatable, Sendable {
    public var inputTokens: Int
    public var outputTokens: Int
    public var cachedTokens: Int
    public var costUSD: Double?
    public var replies: Int

    public init(inputTokens: Int = 0, outputTokens: Int = 0, cachedTokens: Int = 0, costUSD: Double? = nil,
                replies: Int = 0) {
        self.inputTokens = inputTokens
        self.outputTokens = outputTokens
        self.cachedTokens = cachedTokens
        self.costUSD = costUSD
        self.replies = replies
    }

    /// The English line `/cost` adds when the app passes none of its own.
    public var englishSummary: String {
        var parts = ["Input \(inputTokens) tokens", "Output \(outputTokens) tokens", "Cached \(cachedTokens) tokens"]
        if let costUSD { parts.append(String(format: "Cost $%.4f", costUSD)) }
        return "Session so far (\(replies) \(replies == 1 ? "reply" : "replies")): " + parts.joined(separator: " · ")
    }
}

/// The `@` mention being typed in a prompt: the last word of the draft,
/// when it starts with `@`.
public enum VitruvianCodeMention {
    /// What follows the `@` of the draft's last word, or nil when the last
    /// word is not a mention (or the draft ends in a space, which closes it).
    public static func activeQuery(in draft: String) -> String? {
        guard let last = draft.last, !last.isWhitespace else { return nil }
        let word = draft.split(whereSeparator: \.isWhitespace).last.map(String.init) ?? ""
        guard word.hasPrefix("@") else { return nil }
        return String(word.dropFirst())
    }

    /// The draft with its mention swapped for `@path` and a space, so the
    /// next word can be typed at once. A draft with no mention is unchanged.
    public static func replacingActiveQuery(in draft: String, with path: String) -> String {
        guard let query = activeQuery(in: draft) else { return draft }
        let kept = draft.dropLast(query.count + 1)
        return kept + "@" + path + " "
    }

    /// Extracts file-mention paths: only mentions the user picked in the @ popover that are
    /// still in `text` at a token boundary. Typed or pasted `@paths` stay plain text, so
    /// pasted content can never pull a file (for example `@.env`) into the prompt.
    public static func extractCandidates(in text: String, pickedMentions: [String] = []) -> [String] {
        var candidates: [String] = []
        var seen = Set<String>()

        func appendCandidate(_ raw: String) {
            let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
            guard !trimmed.isEmpty, seen.insert(trimmed).inserted else { return }
            candidates.append(trimmed)
        }

        let boundaryPunctuation = CharacterSet(charactersIn: ".,;:!?)]}\"'")
        for picked in pickedMentions where !picked.isEmpty {
            let marker = "@" + picked
            var searchStart = text.startIndex
            while let range = text.range(of: marker, range: searchStart..<text.endIndex) {
                let validStart = range.lowerBound == text.startIndex
                    || text[text.index(before: range.lowerBound)].unicodeScalars.allSatisfy { CharacterSet.whitespacesAndNewlines.contains($0) }
                let validEnd: Bool
                if range.upperBound == text.endIndex {
                    validEnd = true
                } else {
                    let nextChar = text[range.upperBound]
                    validEnd = nextChar.unicodeScalars.allSatisfy {
                        CharacterSet.whitespacesAndNewlines.contains($0) || boundaryPunctuation.contains($0)
                    }
                }
                if validStart && validEnd {
                    appendCandidate(picked)
                    break
                }
                searchStart = range.upperBound
            }
        }

        return candidates
    }
}

extension VitruvianCodeQuickPromptSession {
    /// The effort `/effort` moves to: Auto, Low, Medium, High, Max, and
    /// round again.
    public nonisolated static func nextEffort(after effort: VitruvianCodeEffort) -> VitruvianCodeEffort {
        let order: [VitruvianCodeEffort] = [.automatic, .low, .medium, .high, .max]
        let at = order.firstIndex(of: effort) ?? 0
        return order[(at + 1) % order.count]
    }

    /// Moves back one entry in `promptHistory` when the draft is empty or
    /// still showing the currently recalled history entry. False when the user
    /// has typed or edited their own text.
    @discardableResult
    public func recallPreviousPrompt() -> Bool {
        guard !promptHistory.isEmpty else { return false }
        let matchesCurrentHistory = historyIndex >= 0
            && historyIndex < promptHistory.count
            && draft == promptHistory[historyIndex]
        guard draft.isEmpty || matchesCurrentHistory else {
            historyIndex = -1
            return false
        }
        if historyIndex < 0 { historyIndex = promptHistory.count }
        historyIndex = max(0, historyIndex - 1)
        draft = promptHistory[historyIndex]
        return true
    }

    /// Moves forward one entry in `promptHistory` (or back to an empty draft at
    /// the end) only when `draft` still equals the recalled history entry. If
    /// the user edited the recalled text, resets `historyIndex` and returns
    /// false so Down arrow moves the text caret instead of erasing the draft.
    @discardableResult
    public func recallNextPrompt() -> Bool {
        guard historyIndex >= 0, historyIndex < promptHistory.count else {
            historyIndex = -1
            return false
        }
        guard draft == promptHistory[historyIndex] else {
            historyIndex = -1
            return false
        }
        if historyIndex < promptHistory.count - 1 {
            historyIndex += 1
            draft = promptHistory[historyIndex]
        } else {
            historyIndex = -1
            draft = ""
        }
        return true
    }

    /// The conversation's tokens and cost, added up over the replies that
    /// report them. The cost is nil when no reply reported one.
    public nonisolated static func costTotals(of messages: [VitruvianCodeChatMessage]) -> VitruvianCodeCostTotals {
        var totals = VitruvianCodeCostTotals()
        for message in messages where message.role == .agent {
            let reported = message.inputTokens != nil || message.outputTokens != nil || message.totalCostUSD != nil
            guard reported else { continue }
            totals.replies += 1
            totals.inputTokens += message.inputTokens ?? 0
            totals.outputTokens += message.outputTokens ?? 0
            totals.cachedTokens += message.cachedTokens ?? 0
            if let cost = message.totalCostUSD { totals.costUSD = (totals.costUSD ?? 0) + cost }
        }
        return totals
    }

    /// Return in the composer. A `/` command the chat knows is run here; any
    /// other text is a prompt, which waits behind a turn that is running and
    /// is sent otherwise. `costSummary` words `/cost`'s line, in the app's
    /// language.
    @discardableResult
    public func submitDraft(configuration: VitruvianCodeConfiguration, agentPath: String?,
                            costSummary: (VitruvianCodeCostTotals) -> String = { $0.englishSummary })
        -> VitruvianCodeSubmitOutcome {
        let text = draft.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !text.isEmpty else { return .nothing }
        let wasRunning = isRunning
        if let result = runSlashCommand(text, configuration: configuration, agentPath: agentPath,
                                        costSummary: costSummary) {
            // The agent's own command is a prompt like any other.
            if case .sentToAgent = result { return wasRunning ? .queued : .sent }
            return .command(result)
        }
        if isRunning {
            queue(text)
            draft = ""
            return .queued
        }
        send(text, configuration: configuration, agentPath: agentPath)
        return .sent
    }

    /// Runs `text` when it is a `/` command: the chat's own built-ins here,
    /// anything else (`/compact` included) sent to the agent, which knows
    /// its own. Nil when `text` is not a command, and nothing is done.
    @discardableResult
    public func runSlashCommand(_ text: String, configuration: VitruvianCodeConfiguration, agentPath: String?,
                                costSummary: (VitruvianCodeCostTotals) -> String = { $0.englishSummary })
        -> VitruvianCodeSlashCommandResult? {
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard trimmed.hasPrefix("/"), trimmed.count > 1 else { return nil }
        let parts = trimmed.dropFirst().split(maxSplits: 1, whereSeparator: \.isWhitespace)
        let name = parts.first.map { String($0).lowercased() } ?? ""
        let argument = parts.count > 1 ? String(parts[1]).trimmingCharacters(in: .whitespaces) : ""
        // A path (`/Users/me/notes.txt`) is a prompt, not a command.
        guard !name.isEmpty, !name.contains("/") else { return nil }

        func done(_ result: VitruvianCodeSlashCommandResult) -> VitruvianCodeSlashCommandResult {
            draft = ""
            historyIndex = -1
            return result
        }
        func dispatchPrompt(_ promptText: String) -> VitruvianCodeSlashCommandResult {
            if isRunning {
                queue(promptText)
            } else {
                send(promptText, configuration: configuration, agentPath: agentPath)
            }
            return done(.sentToAgent(promptText))
        }
        switch name {
        case "clear":
            newChat()
            return done(.newChat)
        case "plan":
            if !argument.isEmpty {
                setChatPlanMode(true)
                return dispatchPrompt(argument)
            }
            let next = !effectivePlanMode
            setChatPlanMode(next)
            return done(.planMode(next))
        case "worktree":
            if !argument.isEmpty {
                worktreeMode = true
                return dispatchPrompt(argument)
            }
            worktreeMode.toggle()
            return done(.worktreeMode(worktreeMode))
        case "effort":
            let base = engine?.configuration ?? configuration
            let next = Self.nextEffort(after: base.effort)
            var changed = base
            changed.effort = next
            engine?.updateChatConfiguration(changed)
            return done(.effort(next))
        case "model":
            if argument.isEmpty {
                mode = .chat
                isEditingModel = true
                return done(.editModel)
            }
            engine?.selectModel(argument)
            return done(.model(argument))
        case "cost":
            let totals = Self.costTotals(of: messages)
            mode = .chat
            // Text only: figures on the note itself would be added in
            // again by the next `/cost`.
            messages.append(VitruvianCodeChatMessage(role: .agent, text: costSummary(totals), createdAt: Date()))
            return done(.cost(totals))
        case "fork":
            guard forkCurrentConversation() else { return done(.nothingToFork) }
            if !argument.isEmpty {
                return dispatchPrompt(argument)
            }
            return done(.forked)
        case "race":
            if !argument.isEmpty {
                raceSession.prompt = argument
            }
            openADEPanel(.raceMode, configuration: configuration)
            return done(.adePanel(.raceMode))
        case "diff":
            openADEPanel(.diffReview, configuration: configuration)
            return done(.adePanel(.diffReview))
        case "design":
            if !argument.isEmpty {
                designModeInitialURL = argument
            }
            openADEPanel(.designMode, configuration: configuration)
            return done(.adePanel(.designMode))
        case "jump":
            openADEPanel(.jumpPalette, configuration: configuration)
            return done(.adePanel(.jumpPalette))
        case "inbox":
            openADEPanel(.inbox, configuration: configuration)
            return done(.adePanel(.inbox))
        case "tasks":
            openADEPanel(.tasks, configuration: configuration)
            return done(.adePanel(.tasks))
        case "agents", "account", "accounts":
            openADEPanel(.accountsAndCatalog, configuration: configuration)
            return done(.adePanel(.accountsAndCatalog))
        case "checkpoints", "timeline":
            openADEPanel(.checkpoints, configuration: configuration)
            return done(.adePanel(.checkpoints))
        case "notes":
            openADEPanel(.notes, configuration: configuration)
            return done(.adePanel(.notes))
        case "automations", "orchestrate":
            openADEPanel(.automationsAndOrchestration, configuration: configuration)
            return done(.adePanel(.automationsAndOrchestration))
        default:
            // The agent's own command: a turn like any prompt, or a wait
            // behind the one running.
            return dispatchPrompt(trimmed)
        }
    }

    /// Toggles the Quick Jump (`⌘K`) command palette in both the standalone
    /// Quick Prompt and the Vitruvian extension's floating/docked slot.
    public func toggleQuickJump(configuration: VitruvianCodeConfiguration) {
        if activeADEPanel == .jumpPalette {
            activeADEPanel = nil
        } else {
            openADEPanel(.jumpPalette, configuration: configuration)
        }
    }

    /// Opens an Orca ADE panel and ensures the session is in `.chat` mode so
    /// the ADE overlay sheet renders inside the Quick Prompt or docked slot.
    public func openADEPanel(_ panel: VitruvianCodeADEPanel, configuration: VitruvianCodeConfiguration) {
        switch panel {
        case .jumpPalette:
            loadWorkspaceFiles(configuration: configuration)
            refreshSessions(configuration: configuration)
            refreshTasks(configuration: configuration)
        case .diffReview:
            refreshDiffReview(configuration: configuration)
        case .tasks:
            refreshTasks(configuration: configuration)
        case .notes:
            workspaceNoteStore.setWorktreePath(workingDirectory(for: configuration))
        default:
            break
        }
        if mode != .chat {
            mode = .chat
        }
        activeADEPanel = panel
    }

    /// Source chosen for the Diff Review panel on a chat.
    public enum DiffReviewSelection: Equatable, Sendable {
        case agentReported([VitruvianCodeDiffFile])
        case gitFallback
    }

    /// True when this session uses a live persistent connection (ACP or Claude SDK)
    /// rather than a one-shot command-line invocation.
    public func isLiveChat(for configuration: VitruvianCodeConfiguration) -> Bool {
        if chatConnectionOverride == .commandLine {
            return false
        }
        if liveConnection != nil
            || lastTurnWasPersistent
            || !liveState.plan.isEmpty
            || !liveState.configOptions.isEmpty {
            return true
        }
        if let lastKind = lastTurnConnectionKind {
            return lastKind != .commandLine
        }
        if let configuredKind = effectiveConnectionKind(for: configuration.activeProvider) {
            return configuredKind != .commandLine
        }
        return false
    }

    // MARK: - Live Banners, Compaction, Usage Limit & Failure Recovery

    /// Dismisses a single notice banner by ID without mutating `liveState.notices`.
    public func dismissNotice(id: Int) {
        liveState.dismissNotice(id: id)
    }

    private func upsertCompactionMessage(_ compaction: AgentLiveState.Compaction) {
        if let idx = messages.lastIndex(where: { $0.compaction?.id == compaction.id }) {
            messages[idx].compaction = compaction
            return
        }
        let row = VitruvianCodeChatMessage(role: .agent, text: "", compaction: compaction, createdAt: Date())
        if let replyID,
           let replyIdx = messages.firstIndex(where: { $0.id == replyID }),
           messages[replyIdx].text.isEmpty,
           (messages[replyIdx].toolSteps ?? []).isEmpty,
           messages[replyIdx].approvalRequest == nil,
           messages[replyIdx].question == nil {
            messages.insert(row, at: replyIdx)
        } else {
            messages.append(row)
        }
    }

    /// True when the idle Compact/Keep suggestion chip should appear above the composer.
    public func shouldShowCompactionChip(for configuration: VitruvianCodeConfiguration) -> Bool {
        let isClaude = configuration.activeProvider.route == .claude
        let isCompacting = liveState.compactions.contains(where: \.isInProgress)
        let usage = currentContextUsage(provider: configuration.activeProvider, model: configuration.model)
        return AgentCompactionSuggestion.shouldShow(
            isIdle: !isRunning,
            isLiveChat: isLiveChat(for: configuration),
            isClaude: isClaude,
            isCompacting: isCompacting,
            isDismissed: compactionChipDismissed,
            contextUsage: usage
        )
    }

    /// Hides the Compact/Keep chip for this chat until the next compaction occurs.
    public func keepContextWithoutCompacting() {
        compactionChipDismissed = true
    }

    /// Sends `/compact` to compact context while preserving whatever the user typed in the draft.
    public func compactFromSuggestion(configuration: VitruvianCodeConfiguration, agentPath: String?) {
        guard !isRunning else { return }
        let typed = draft
        send("/compact", configuration: configuration, agentPath: agentPath)
        draft = typed
    }

    /// Dismisses the active usage-limit banner without sending anything.
    public func dismissUsageLimit() {
        liveState.clearUsageLimit()
    }

    /// Clears the active usage-limit banner if its reset time has already passed.
    public func clearExpiredUsageLimit(now: Date = Date()) {
        _ = liveState.clearUsageLimitIfExpired(now: now)
    }

    /// Explicit user-triggered resume after a usage limit's reset time has passed.
    /// Never called automatically; returns false when the limit has not reset yet.
    @discardableResult
    public func resumeAfterUsageLimit(
        configuration: VitruvianCodeConfiguration,
        agentPath: String?,
        now: Date = Date()
    ) -> Bool {
        guard !isRunning,
              let limit = liveState.usageLimit,
              AgentUsageLimitState.canResume(limit, now: now) else {
            return false
        }
        liveState.clearUsageLimit()
        if let failed = lastFailedPrompt, !failed.isEmpty {
            lastFailedPrompt = nil
            resend(failed, configuration: configuration, agentPath: agentPath)
        } else if let waiting = queuedPrompt, !waiting.isEmpty {
            queuedPrompt = nil
            send(waiting, configuration: configuration, agentPath: agentPath)
        }
        return true
    }

    /// Dismisses the error card's failed prompt state (keeps lock state when locked).
    public func dismissFailedTurn() {
        lastFailedPrompt = nil
        if !isConnectionLockedAfterFailures {
            lastLiveFailure = nil
        }
    }

    /// Sets a per-chat override to use the command-line connection for this chat only
    /// (leaving the provider's saved setting untouched) and re-sends the failed prompt once.
    public func useCommandLineForThisChat(
        configuration: VitruvianCodeConfiguration,
        agentPath: String?
    ) {
        guard !isRunning else { return }
        let promptToSend = lastFailedPrompt
        lastFailedPrompt = nil
        chatConnectionOverride = .commandLine
        persistCurrentChatConnectionOverride()
        resetLiveConnectionState(keepingWorktree: true)
        lastTurnWasPersistent = false
        lastTurnConnectionKind = .commandLine
        if let prompt = promptToSend, !prompt.isEmpty {
            resend(prompt, configuration: configuration, agentPath: agentPath)
        }
    }

    /// Signs in with a method from the failure card, then retries the failed prompt.
    ///
    /// An agent method reconnects at once: the new connection sends `authenticate` with it
    /// before opening the session. A terminal method opens the sign-in sheet (`signInRun`); the
    /// user starts it there. Exit status 0 reconnects and retries; any other end, or Cancel,
    /// leaves the card as it is and retries nothing (ACP: protocol/authentication).
    public func signIn(
        with method: AgentSignInMethod,
        configuration: VitruvianCodeConfiguration,
        agentPath: String?
    ) {
        guard !isRunning, signInRun == nil else { return }
        switch method.kind {
        case .agent:
            pendingSignInMethodID = method.id
            resetLiveConnectionState(keepingWorktree: true)
            retryFailedPrompt(configuration: configuration, agentPath: agentPath)
        case .terminal:
            guard let run = ACPSignInRun(method: method, launcher: signInLauncher) else { return }
            run.onFinished = { [weak self, weak run] state in
                guard let self, let run, self.signInRun === run, state == .succeeded else { return }
                self.signInRun = nil
                // The agent reads the credentials its login saved only when it starts again.
                self.resetLiveConnectionState(keepingWorktree: true)
                self.retryFailedPrompt(configuration: configuration, agentPath: agentPath)
            }
            signInRun = run
        }
    }

    /// Closes the sign-in sheet, ending the sign-in program if it still runs.
    public func closeSignIn() async {
        guard let run = signInRun else { return }
        signInRun = nil
        await run.cancel()
    }

    /// Retries the failed prompt once, with the files that went with it. Does nothing while a
    /// turn runs, so a second click cannot send it again or overlap the first.
    public func retryFailedPrompt(configuration: VitruvianCodeConfiguration, agentPath: String?) {
        guard !isRunning, let prompt = lastFailedPrompt, !prompt.isEmpty else { return }
        resend(prompt, configuration: configuration, agentPath: agentPath)
    }

    /// Sends a failed prompt again with its own attachments and picked mentions, leaving
    /// whatever the user has meanwhile put in the composer where it is.
    private func resend(_ prompt: String, configuration: VitruvianCodeConfiguration, agentPath: String?) {
        guard !isRunning else { return }
        let composerAttachments = attachments
        let composerMentions = pickedMentions
        let composerDraft = draft
        attachments = lastTurnAttachments
        pickedMentions = lastTurnPickedMentions
        send(prompt, configuration: configuration, agentPath: agentPath)
        attachments = composerAttachments
        pickedMentions = composerMentions
        draft = composerDraft
    }

    private struct ConfigReapplyError: LocalizedError {
        let message: String
        var errorDescription: String? { message }
    }

    /// Puts this chat's remembered settings (model, effort, ...) back on a connection that just
    /// started on the agent's defaults, before the first prompt on it. A choice the agent no
    /// longer offers is dropped. If an offered choice cannot be applied, this throws, so the turn
    /// fails instead of silently running on a different model.
    private func reapplyRememberedConfig(
        on persistent: any PersistentAgentConnection,
        eventsBeforeStart: Int
    ) async throws {
        guard !rememberedConfigChoices.isEmpty, persistent.capabilities.configOptions else { return }
        // The new agent's own list arrives on the event stream; judge offers by it, not by the old one.
        var waited = 0
        while configOptionsEventCount == eventsBeforeStart, waited < 200, !stoppedByUser {
            try? await Task.sleep(nanoseconds: 5_000_000)
            waited += 1
        }
        guard configOptionsEventCount != eventsBeforeStart else { return }
        for id in rememberedConfigChoices.keys.sorted() {
            guard !stoppedByUser, let value = rememberedConfigChoices[id] else { return }
            guard let option = liveState.configOptions.first(where: { $0.id == id }),
                  Self.option(option, offers: value) else {
                rememberedConfigChoices[id] = nil
                continue
            }
            if option.value == value { continue }
            do {
                let updated = try await persistent.setConfigOption(id, value)
                if !updated.isEmpty { liveState.apply(.configOptions(shownConfigOptions(updated))) }
            } catch {
                liveConfigOptionError = strings.configOptionUpdateFailed
                throw ConfigReapplyError(message: strings.configOptionUpdateFailed)
            }
        }
    }

    private nonisolated static func option(_ option: AgentConfigOption, offers value: AgentConfigValue) -> Bool {
        switch value {
        case .string(let text): return option.options.contains(text)
        case .bool:
            if case .bool = option.value { return true }
            return false
        }
    }

    /// Updates a live session config option (model, effort, etc.) on the open connection.
    /// Never starts a connection early, never mutates optimistically before confirmation,
    /// and refuses mode/permission options (those go only through the mode picker).
    @discardableResult
    /// `allowsModeOptions` is for a registry agent, whose modes are its own and picked in the
    /// settings row; agy's go only through the approval picker.
    public func setLiveConfigOption(id: String, value: AgentConfigValue, allowsModeOptions: Bool = false) async -> Bool {
        guard !isRunning, !isUpdatingLiveConfigOption else { return false }
        liveConfigOptionError = nil
        let trimmedID = id.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmedID.isEmpty else { return false }
        if !allowsModeOptions {
            guard trimmedID != ACPSessionConfigState.sessionModeOptionID, trimmedID.lowercased() != "mode" else {
                return false
            }
            if let existing = liveState.configOptions.first(where: { $0.id == trimmedID }),
               existing.category?.trimmingCharacters(in: .whitespacesAndNewlines).lowercased() == "mode" {
                return false
            }
        }
        guard let active = liveConnection, active.isConnected else {
            liveConfigOptionError = strings.configOptionUnavailable
            return false
        }
        isUpdatingLiveConfigOption = true
        defer { isUpdatingLiveConfigOption = false }
        do {
            let updated = try await active.setConfigOption(trimmedID, value)
            guard liveConnection === active else { return false }
            if !updated.isEmpty {
                liveState.apply(.configOptions(shownConfigOptions(updated)))
            }
            rememberedConfigChoices[trimmedID] = value
            liveConfigOptionError = nil
            return true
        } catch {
            guard liveConnection === active else { return false }
            liveConfigOptionError = strings.configOptionUpdateFailed
            return false
        }
    }

    /// Resolves `@`-mentioned file paths against `workingDirectory` off the main thread for live connections,
    /// separating valid working-directory files from paths that escape `workingDirectory`.
    public nonisolated static func resolveLiveMentions(
        in text: String,
        pickedMentions: [String],
        workingDirectory: String
    ) -> (resourcePaths: [String], blockedPaths: [String]) {
        let candidates = VitruvianCodeMention.extractCandidates(in: text, pickedMentions: pickedMentions)
        guard !candidates.isEmpty else { return ([], []) }
        var resourcePaths: [String] = []
        var seenResources = Set<String>()
        var blockedPaths: [String] = []
        var seenBlocked = Set<String>()
        for candidate in candidates {
            let outcome = VitruvianCodeDiffParser.readSafeWorkingDirectoryFileResult(
                path: candidate,
                workingDirectory: workingDirectory,
                maxBytes: VitruvianCodeDiffParser.maxMentionFileBytes,
                readContent: false
            )
            switch outcome {
            case .text(let resolvedPath, _, _), .nonTextOrOversize(let resolvedPath, _):
                if seenResources.insert(resolvedPath).inserted {
                    resourcePaths.append(resolvedPath)
                }
            case .outsideWorkingDirectory:
                if seenBlocked.insert(candidate).inserted {
                    blockedPaths.append(candidate)
                }
            case .notRegularFileOrMissing:
                break
            }
        }
        return (resourcePaths, blockedPaths)
    }

    /// Collects agent-reported diffs from finished, non-error, non-denied tool steps in
    /// the latest turn (every agent message after the most recent user prompt).
    public nonisolated static func latestTurnReportedDiffs(
        from messages: [VitruvianCodeChatMessage]
    ) -> [VitruvianCodeToolStep.Diff] {
        let startIndex: Int
        if let lastUser = messages.lastIndex(where: { $0.role == .user }) {
            startIndex = messages.index(after: lastUser)
        } else {
            startIndex = messages.startIndex
        }
        guard startIndex < messages.endIndex else { return [] }
        let blockedApprovalStepIDs: Set<String> = Set(
            messages[startIndex...].compactMap { message -> String? in
                guard message.role == .agent,
                      let req = message.approvalRequest,
                      req.status == .denied || req.status == .pending else {
                    return nil
                }
                return req.id
            }
        )
        var collected: [VitruvianCodeToolStep.Diff] = []
        for message in messages[startIndex...] where message.role == .agent {
            for step in message.toolSteps ?? [] {
                guard step.isFinished,
                      !step.isError,
                      !blockedApprovalStepIDs.contains(step.id) else {
                    continue
                }
                collected.append(contentsOf: step.diffs)
            }
        }
        return collected
    }

    /// Chooses agent-reported diffs when available for a live chat, otherwise `.gitFallback`.
    public nonisolated static func selectDiffReviewSource(
        isLiveChat: Bool,
        messages: [VitruvianCodeChatMessage],
        workingDirectory: String? = nil
    ) -> DiffReviewSelection {
        guard isLiveChat else { return .gitFallback }
        let diffs = latestTurnReportedDiffs(from: messages)
        let files = VitruvianCodeDiffParser.buildDiffFiles(from: diffs, workingDirectory: workingDirectory)
        return files.isEmpty ? .gitFallback : .agentReported(files)
    }

    internal func waitForDiffReviewRefresh() async {
        await diffReviewTask?.value
    }

    /// Loads agent-reported diffs for the active live turn when available, falling back
    /// to `git diff` from the working directory (and always using git for command-line chats).
    public func refreshDiffReview(configuration: VitruvianCodeConfiguration) {
        diffReviewGeneration &+= 1
        let generation = diffReviewGeneration
        diffReviewTask?.cancel()
        let dir = workingDirectory(for: configuration)
        let isLive = isLiveChat(for: configuration)
        let reportedDiffs = isLive ? Self.latestTurnReportedDiffs(from: messages) : []
        let buildFiles = diffReviewFilesBuilder
        let runProgram = environment.runProgram
        diffReviewTask = Task { [weak self] in
            if !reportedDiffs.isEmpty {
                let files = await Task.detached(priority: .userInitiated) {
                    buildFiles(reportedDiffs, dir)
                }.value
                guard let self, self.diffReviewGeneration == generation else { return }
                if !files.isEmpty {
                    self.diffReviewSession.loadFiles(files, source: .agentReported)
                    return
                }
            }
            let headDiff = await runProgram("git", ["-C", dir, "diff", "HEAD"])
            guard let self, self.diffReviewGeneration == generation else { return }
            let resolvedDiff: String
            if let headDiff, !headDiff.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                resolvedDiff = headDiff
            } else {
                resolvedDiff = await runProgram("git", ["-C", dir, "diff"]) ?? ""
            }
            guard self.diffReviewGeneration == generation else { return }
            self.diffReviewSession.loadDiff(resolvedDiff)
        }
    }

    /// Loads open GitHub pull requests and issues from the working directory into `taskItems`.
    public func refreshTasks(configuration: VitruvianCodeConfiguration) {
        let dir = workingDirectory(for: configuration)
        let runProgram = environment.runProgram
        Task { [weak self] in
            let prCmd = "cd \"$1\" && gh pr list --json number,title,headRefName,url,state,statusCheckRollup --limit 20"
            let issueCmd = "cd \"$1\" && gh issue list --json number,title,url,state,labels --limit 20"
            async let prsOut = runProgram("/bin/sh", ["-c", prCmd, "sh", dir])
            async let issuesOut = runProgram("/bin/sh", ["-c", issueCmd, "sh", dir])
            let prs = (await prsOut).map(VitruvianCodeTaskService.parseGitHubPRs(json:)) ?? []
            let issues = (await issuesOut).map(VitruvianCodeTaskService.parseGitHubIssues(json:)) ?? []
            guard let self else { return }
            if !prs.isEmpty || !issues.isEmpty {
                self.taskItems = prs + issues
            }
        }
    }

    /// Starts a Multi-Agent Race Mode run across `specs` in isolated worktrees.
    public func startRace(
        specs: [(provider: VitruvianCodeCLIProvider, model: String)],
        configuration: VitruvianCodeConfiguration
    ) {
        let baseDir = workingDirectory(for: configuration)
        let promptText = raceSession.prompt.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            ? (draft.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ? "Solve the current task" : draft)
            : raceSession.prompt
        let runProgram = environment.runProgram
        let runProgramChecked = environment.runProgramChecked
        Task { [weak self] in
            guard let self else { return }
            await self.raceSession.startRace(
                prompt: promptText,
                specs: specs,
                baseDirectory: baseDir,
                runGit: runProgramChecked
            )
            for contender in self.raceSession.contenders where contender.status == .running {
                let contenderID = contender.id
                let worktreePath = contender.worktree.worktreePath
                let branchName = contender.worktree.branchName
                let provider = contender.provider
                let model = contender.model
                Task { [weak self] in
                    let startedAt = Date()
                    let effectiveModel = model.isEmpty ? configuration.model : model
                    let output: String?
                    if let command = VitruvianCodeSupport.providerCommand(
                        template: provider.commandTemplate,
                        prompt: promptText,
                        model: effectiveModel
                    ) {
                        let quotedArgs = ([command.executable] + command.arguments).map { arg in
                            "'" + arg.replacingOccurrences(of: "'", with: "'\\''") + "'"
                        }.joined(separator: " ")
                        output = await runProgram("/bin/sh", ["-c", "cd \"$1\" && \(quotedArgs)", "sh", worktreePath])
                    } else {
                        output = await runProgram("/bin/sh", ["-c", "cd \"$1\" && git status --short", "sh", worktreePath])
                    }
                    let durationMs = max(1, Int(Date().timeIntervalSince(startedAt) * 1000))
                    let diffStat = await runProgram("git", ["-C", worktreePath, "diff", "--shortstat", "HEAD"])
                    guard let self else { return }
                    if let output {
                        let preview = output.trimmingCharacters(in: .whitespacesAndNewlines)
                        self.raceSession.updateContender(
                            id: contenderID,
                            status: .completed,
                            responseText: preview.isEmpty ? "Completed in \(branchName)" : preview,
                            durationMs: durationMs,
                            diffStat: diffStat
                        )
                    } else {
                        self.raceSession.updateContender(
                            id: contenderID,
                            status: .failed("Contender command failed"),
                            durationMs: durationMs,
                            diffStat: diffStat
                        )
                    }
                }
            }
        }
    }

    /// Picks the winning contender in Multi-Agent Race Mode and switches the workspace to its worktree.
    public func pickRaceWinner(id: UUID) {
        let runProgramChecked = environment.runProgramChecked
        Task { [weak self] in
            guard let self else { return }
            if let winner = await self.raceSession.pickWinner(id: id, runGit: runProgramChecked),
               let engine = self.engine {
                var next = engine.configuration
                next.workingDirectory = winner.worktree.worktreePath
                engine.updateChatConfiguration(next)
            }
        }
    }

    /// Builds the unified `⌘K` jump palette targets from active sessions, worktrees, workspace files, slash commands, 27 CLI presets, accounts, and tasks.
    public func buildJumpTargets(configuration: VitruvianCodeConfiguration) -> [VitruvianCodeJumpTarget] {
        var targets: [VitruvianCodeJumpTarget] = []
        for s in sessions {
            targets.append(VitruvianCodeJumpTarget(
                id: "session:\(s.id)",
                kind: .session,
                title: s.title,
                subtitle: "Session · \(s.steps) steps",
                payload: s.id
            ))
        }
        for w in worktreeManager.worktrees {
            targets.append(VitruvianCodeJumpTarget(
                id: "worktree:\(w.id.uuidString)",
                kind: .worktree,
                title: w.branchName,
                subtitle: w.worktreePath,
                payload: w.worktreePath
            ))
        }
        for file in workspaceFiles.prefix(200) {
            targets.append(VitruvianCodeJumpTarget(
                id: "file:\(file)",
                kind: .file,
                title: (file as NSString).lastPathComponent,
                subtitle: file,
                payload: file
            ))
        }
        for cmd in slashCommands {
            targets.append(VitruvianCodeJumpTarget(
                id: "command:\(cmd.name)",
                kind: .slashCommand,
                title: "/\(cmd.name)",
                subtitle: cmd.description,
                payload: "/\(cmd.name)"
            ))
        }
        for preset in VitruvianCodeCatalog.allPresets {
            targets.append(VitruvianCodeJumpTarget(
                id: "agent:\(preset.id)",
                kind: .agentPreset,
                title: preset.name,
                subtitle: "CLI: \(preset.executableName)",
                payload: preset.id
            ))
        }
        for acct in accountManager.profiles {
            targets.append(VitruvianCodeJumpTarget(
                id: "account:\(acct.id.uuidString)",
                kind: .account,
                title: "\(acct.providerName) — \(acct.accountLabel)",
                subtitle: acct.emailOrHandle,
                payload: acct.id.uuidString
            ))
        }
        for task in taskItems {
            targets.append(VitruvianCodeJumpTarget(
                id: "task:\(task.id)",
                kind: .task,
                title: "\(task.numberOrKey) \(task.title)",
                subtitle: task.branchName.isEmpty ? (task.url ?? "") : task.branchName,
                payload: task.id
            ))
        }
        return targets
    }

    // MARK: Attachments

    /// Adds a file for the next turn; one already attached is not added
    /// twice. False when it was already there.
    @discardableResult
    public func addAttachment(url: URL) -> Bool {
        let standardized = url.standardizedFileURL
        guard !attachments.contains(where: { $0.url.standardizedFileURL == standardized }) else { return false }
        attachments.append(VitruvianCodeAttachment(url: standardized))
        return true
    }

    public func removeAttachment(id: UUID) {
        attachments.removeAll { $0.id == id }
    }

    /// Attaches what the pasteboard holds: its files, or else an image
    /// (a screenshot copied to the clipboard), written to a PNG in the
    /// temporary folder. False when it held neither.
    @discardableResult
    public func pasteFromClipboard(_ pasteboard: NSPasteboard = .general) -> Bool {
        let options: [NSPasteboard.ReadingOptionKey: Any] = [.urlReadingFileURLsOnly: true]
        if let urls = pasteboard.readObjects(forClasses: [NSURL.self], options: options) as? [URL], !urls.isEmpty {
            for url in urls { addAttachment(url: url) }
            return true
        }
        guard let png = Self.pngData(from: pasteboard) else { return false }
        return attachImage(data: png)
    }

    /// Attaches an image given as data (pasted, or dropped from an app that
    /// gives no file), written to a PNG in the temporary folder. False when
    /// the data is no image.
    @discardableResult
    public func attachImage(data: Data) -> Bool {
        let png: Data
        if data.starts(with: [0x89, 0x50, 0x4E, 0x47]) {
            png = data
        } else if let image = NSBitmapImageRep(data: data),
                  let converted = image.representation(using: .png, properties: [:]) {
            png = converted
        } else {
            return false
        }
        let file = FileManager.default.temporaryDirectory
            .appendingPathComponent("vitruvian-code-paste-\(UUID().uuidString.prefix(8)).png")
        guard (try? png.write(to: file, options: .atomic)) != nil else { return false }
        attachments.append(VitruvianCodeAttachment(url: file, isImage: true))
        return true
    }

    /// True when the pasteboard holds an image and no text: what ⌘V in the
    /// composer attaches instead of pasting.
    public nonisolated static func pasteboardHasImageOnly(_ pasteboard: NSPasteboard) -> Bool {
        let types = pasteboard.types ?? []
        guard !types.contains(.string) else { return false }
        return types.contains(.png) || types.contains(.tiff)
    }

    nonisolated static func pngData(from pasteboard: NSPasteboard) -> Data? {
        if let png = pasteboard.data(forType: .png) { return png }
        guard let tiff = pasteboard.data(forType: .tiff), let image = NSBitmapImageRep(data: tiff) else { return nil }
        return image.representation(using: .png, properties: [:])
    }

    // MARK: @ mentions

    /// The `@` query in the draft, when one is being typed.
    public var activeMentionQuery: String? {
        VitruvianCodeMention.activeQuery(in: draft)
    }

    /// The working folder's files that match the `@` being typed.
    public var matchingWorkspaceFiles: [String] {
        guard draft != suggestionsHiddenFor, let query = activeMentionQuery else { return [] }
        return VitruvianCodeSupport.filterWorkspaceFiles(workspaceFiles, query: query, limit: 8)
    }

    /// Reads the working folder's files for `@` mentions, off the main
    /// thread, once per folder; a folder already read is answered at once.
    public func loadWorkspaceFiles(configuration: VitruvianCodeConfiguration) {
        let directory = workingDirectory(for: configuration)
        guard workspaceFilesDirectory != directory else { return }
        workspaceFilesDirectory = directory
        if let cached = workspaceFilesCache[directory] {
            workspaceFiles = cached
            return
        }
        workspaceFiles = []
        Task { [weak self] in
            let files = await Task.detached(priority: .utility) {
                VitruvianCodeSupport.listWorkspaceFiles(in: directory, limit: 5000)
            }.value
            guard let self else { return }
            self.workspaceFilesCache[directory] = files
            if self.workspaceFilesDirectory == directory { self.workspaceFiles = files }
        }
    }

    /// Puts the chosen file in place of the `@` being typed.
    public func completeMention(with path: String) {
        draft = VitruvianCodeMention.replacingActiveQuery(in: draft, with: path)
        if !pickedMentions.contains(path) {
            pickedMentions.append(path)
        }
    }

    /// Puts the chosen command in the composer: `/name ` ready for an
    /// argument when it takes one, else `/name`, to run on Return.
    public func completeSlashCommand(_ command: VitruvianCodeSlashCommand) {
        draft = "/" + command.name + (command.argumentHint == nil ? "" : " ")
    }
}
