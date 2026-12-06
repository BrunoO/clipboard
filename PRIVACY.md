# Privacy Policy for CipherClipboard

**Effective date:** 2026-12-06

CipherClipboard is a local desktop clipboard manager. This policy explains what data the app handles and how that data is used.

## Summary

- CipherClipboard works locally on your device.
- Clipboard history is stored locally in an encrypted database on your device.
- CipherClipboard does **not** send your clipboard data, settings, or analytics to the developer.
- CipherClipboard does **not** include advertising or third-party analytics SDKs.

## Data the app handles

Depending on how you use the app, CipherClipboard may handle:

- **Clipboard content you copy**, such as text, images, file references, and links, so it can show your clipboard history and let you paste/copy items again.
- **Item metadata you create in the app**, such as favorites/pins, annotations, and app settings.
- **Source app information** (optional), such as the name of the app you copied from, if you enable source-app recording.
- **Local shell history entries** (optional), only when you use the shell-history import feature. CipherClipboard reads supported local history files to show commands you can choose to save; it does not execute those commands.

## How data is stored

- Data is stored locally on your device.
- The clipboard history database is encrypted at rest (AES-256 via SQLCipher).
- The database encryption key is stored in your operating system's secure credential store when available (for example, macOS Keychain, Windows Credential Manager, or Linux Secret Service). If the secure store is unavailable, CipherClipboard may use a local protected key file on your device and will show a warning in the app.

## Data sharing and transmission

CipherClipboard does not transmit your clipboard history or personal information to the developer or to third-party servers.

The app may open a web page in your default browser only when you choose to open a link (for example, a link you copied or the project page). Those websites are governed by their own privacy policies.

## Your choices and controls

You can control your data from within the app, including:

- Clearing clipboard history.
- Disabling or limiting features such as source-app recording or image text/QR indexing.
- Deleting individual items, annotations, and stored source-app data.
- Uninstalling the app and removing its local data from your device.

## Children's privacy

CipherClipboard is not directed to children and does not knowingly collect personal information from children.

## Changes to this policy

This policy may be updated from time to time. The latest version will be published in the project's GitHub repository with an updated effective date.

## Contact

For questions about this policy, please open an issue on the project repository:

https://github.com/BrunoO/clipboard/issues
