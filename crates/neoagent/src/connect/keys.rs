//! Where keys are kept: the computer's own password store (Keychain on macOS, Credential Manager
//! on Windows, the Secret Service on Linux). Never a file of NeoSet's.

use super::Provider;

const SERVICE: &str = "NeoSet Studio";

fn entry(p: Provider) -> Result<keyring::Entry, keyring::Error> {
    keyring::Entry::new(SERVICE, &format!("neoagent-{}", p.id()))
}

/// The key kept for a provider, if there is one. May ask the person to unlock their store.
pub fn load(p: Provider) -> Option<String> {
    entry(p).and_then(|e| e.get_password()).ok().filter(|k| !k.is_empty())
}

/// Keeps a key. `false`: this computer has no password store that works, so the key is gone when
/// NeoSet closes.
pub fn save(p: Provider, key: &str) -> bool {
    entry(p).and_then(|e| e.set_password(key)).is_ok()
}

/// Forgets a key.
pub fn forget(p: Provider) {
    // Nothing to forget is as good as forgotten.
    let _ = entry(p).and_then(|e| e.delete_credential());
}
