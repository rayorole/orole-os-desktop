//! Model providers (`llm.*`) and the command line agents that sign in by themselves (`cli.providers.*`).

use crate::{Empty, Id, Secret};

text_enum! {
    enum ProviderKind { Builtin "builtin", Manifest "manifest", Account "account", }

    enum CliAuth { SignedIn "signed_in", SignedOut "signed_out", Unknown "unknown", }

    enum CliSource {
        None "",
        /// A path the person chose.
        Override "override",
        /// Installed by the daemon.
        Managed "managed",
        System "system",
    }
}

wire! {
    struct ProviderStatus { id: String, name: String, kind: ProviderKind, connected: bool, }
    omit {
        /// The last four characters of the key.
        key_hint: String,
        /// Not set until the key was tried.
        valid: Option<bool>,
        error: String,
        account: Option<Account>,
    }

    struct Account {}
    omit { label: String, remaining: Option<f64>, limit: Option<f64>, }

    struct ConnectRequest { id: String, api_key: Secret, }

    struct AuthStart { url: String, }

    struct AuthFinish { code: Secret, }

    struct Model { id: String, name: String, caps: Caps, reasoning: Vec<String>, }

    struct Caps {
        tools: bool,
        vision: bool,
        pdf: bool,
        reasoning: bool,
        hosted_tools: Vec<String>,
        deep_research: bool,
        /// 0 when unknown.
        context_window: i64,
    }

    /// Models as `provider/model`.
    struct Defaults { chat_model: String, memory_model: String, }

    struct Change {}
    omit {
        /// Empty when any provider may have changed.
        id: String,
    }

    struct CliStatus {
        id: String,
        name: String,
        installed: bool,
        update_available: bool,
        auth: CliAuth,
        installable: bool,
    }
    omit {
        path: String,
        source: CliSource,
        version: String,
        latest: String,
        account: String,
        problem: String,
    }
}

methods! {
    ProvidersList "llm.providers.list" Empty => [ProviderStatus];
    ProvidersConnect "llm.providers.connect" ConnectRequest => ProviderStatus;
    ProvidersDisconnect "llm.providers.disconnect" Id => Empty;
    ProvidersTest "llm.providers.test" Id => ProviderStatus;
    Models "llm.models" Id => [Model];
    DefaultsGet "llm.defaults.get" Empty => Defaults;
    DefaultsSet "llm.defaults.set" Defaults => Defaults;
    OpenrouterAuthStart "llm.openrouter.auth.start" Empty => AuthStart;
    OpenrouterAuthFinish "llm.openrouter.auth.finish" AuthFinish => ProviderStatus;

    CliList "cli.providers.list" Empty => [CliStatus];
    CliInstall "cli.providers.install" Id => CliStatus slow;
    CliLogin "cli.providers.login" Id => CliStatus slow;
    CliLogout "cli.providers.logout" Id => CliStatus;
}
