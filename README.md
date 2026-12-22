<div align="center">

<img src="docs/banner.png" alt="Completely made with AI: Flare was designed, written, tested and packaged by Claude (Anthropic) from plain-English instructions." width="100%">

</div>

<div align="center">

# Flare

</div>

<div align="center">

A fast, Raycast-style launcher for Windows with Claude and Gemini built in, written in native Rust  
**Every line of it was written by AI.**

</div>

<div align="center">

[![Download](https://img.shields.io/github/v/release/phsrp/flare?label=download&color=c4a7e7&style=for-the-badge)](https://github.com/phsrp/flare/releases/latest) ![Made with AI](https://img.shields.io/badge/made%20with-AI-ebbcba?style=for-the-badge) ![Windows](https://img.shields.io/badge/platform-Windows-31748f?style=for-the-badge) ![Rust](https://img.shields.io/badge/native-Rust-f6c177?style=for-the-badge)

</div>

## What's inside

- **Press Alt+Space to open Flare** from anywhere, or pick your own hotkey in Settings.
- **Search everything:** apps, commands, files, a URL, or math. Fuzzy matching means `vsc` finds *Visual Studio Code*, and things you use often rise to the top.
- **AI with your own keys:** Quick AI (type a question, press Tab), AI Chat with saved history, image and text attachments, and web search. Works with Claude and Gemini; there's no subscription and nothing goes through a middleman.
- **AI Commands:** select text in any app and fix its grammar, rewrite it, summarize it, explain code, translate it, and more. Make your own with `{selection}` in the prompt.
- **MCP tools:** give Claude tools like file access, GitHub or a browser, in the same format as Claude Desktop. Type `@name` in a chat to use a server. Anything that could change something asks you first.
- **Dictation:** hold **Ctrl+Win** and talk, or press **Win+H**. Whisper runs on your PC, then an optional AI pass removes the ums and fixes punctuation. Pick the languages you speak and it never translates.
- **Clipboard History on Win+V:** text, images, links, colors and files, searchable, with pins. Password managers are ignored.
- **Snippets with text expansion**, **Quicklinks**, **Emoji & Symbols**, **Floating Notes**, **Color Picker**
- **Spotify:** search songs, artists, albums and playlists and play them, queue songs, like what's playing, and skip or pause, all from Flare.
- **Timers and Pomodoro:** type `timer 10m tea` and press Enter. Pomodoro runs 25-minute focus sessions with breaks and tells you when to switch.
- **Focus mode:** pick apps and sites (Discord, YouTube…) and Flare minimizes them whenever they come to the front, for as long as you choose. Pomodoro can turn it on for you while you work.
- **Steam games** show up in search, plus **Hide Desktop Icons** and an **OLED Screen Saver** (pure black with a dim clock that moves every minute)
- **Window management**, **Switch Windows**, **Kill Process**, system commands and Windows Settings shortcuts
- **Script Commands** in the same format as Raycast's (PowerShell, Python, JavaScript, Batch)
- **Themes:** Dark, Light, Rosé Pine, Rosé Pine Moon and Rosé Pine Dawn, plus an optional frosted-glass window
- **Light on your PC:** one 13 MB exe, no Electron, and next to no CPU while it waits
- **Updates itself:** checks for a new version every time it starts

## Previews

<div align="center">

<img src="docs/root.png" alt="Root search" width="100%">

<img src="docs/chat.png" alt="AI Chat" width="48%"> <img src="docs/commands.png" alt="AI Commands" width="48%">

<img src="docs/settings.png" alt="Settings" width="48%"> <img src="docs/calculator.png" alt="Calculator with unit conversion" width="48%">

</div>

## How to download

1. Open the [latest release](https://github.com/phsrp/flare/releases/latest) (the purple **download** button at the top of this page does the same).
2. Under **Assets**, download `flare.exe`. It's the whole app: nothing to install.
3. Put it somewhere it can stay, such as `C:\Users\<you>\Apps\Flare\`, and run it.
4. **If Windows says "Windows protected your PC":** the app is not code-signed yet, so Windows is careful with it. Click **More info**, then **Run anyway**.
5. Press **Alt+Space**. A welcome page shows you around; press **Enter** to add your AI keys.

To start Flare when you sign in, turn on **Settings → General → Startup**.

### Updating

Flare checks for a new version every time it starts. When there is one, a notification tells you; open **Check for Updates** in Flare and press Enter. The new version downloads next to the old one and takes its place when Flare restarts. Your settings, history and notes are always kept.

### Coming from Flare 1 (the Electron version)?

Just run the new `flare.exe`. It picks up your settings, API keys, clipboard history, snippets, quicklinks, chats and Whisper models from `%APPDATA%\flare` on its own.

## Setting up AI

1. Get a key:
   - **Claude:** [console.anthropic.com](https://console.anthropic.com) → API Keys
   - **Gemini:** [aistudio.google.com](https://aistudio.google.com) → Get API key
2. Open Flare, press **Ctrl+,** and go to the **AI** tab.
3. Paste the key. It's saved on its own, encrypted with Windows' data protection, and only ever sent to Anthropic or Google.

## Setting up Spotify

Search Spotify works straight away: it opens your search in the Spotify app. To get results, playback and likes inside Flare:

1. Open [developer.spotify.com/dashboard](https://developer.spotify.com/dashboard) and sign in with your Spotify account.
2. Click **Create app**. Give it any name, set the **Redirect URI** to `http://127.0.0.1:43821/callback`, and tick **Web API**.
3. Copy the app's **Client ID**, run **Connect Spotify** in Flare, paste it, and sign in in your browser.

Playing music from Flare needs Spotify Premium (Spotify's rule for apps like this). Your sign-in is stored encrypted on your PC, and there's no secret key to keep safe.

## Setting up dictation

Open **Settings → Dictation** and click **Download & Set Up**. Flare downloads [whisper.cpp](https://github.com/ggml-org/whisper.cpp) and a speech model once (about 150 MB). After that:

- **Hold Ctrl+Win** and talk, then let go, or press **Win+H** to start and again to stop. **Esc** cancels.
- Pick every language you speak under **Languages**. With one, Whisper always uses it. With several, it works out which one you're speaking, but never answers in a language you didn't pick.
- Add names and words to the **Dictionary** so they're spelled right.

## What the version numbers mean

Every version is three numbers separated by dots, for example **2.0.0**:

```
  2   .   0   .   0
  │       │       └── minor update: fixes and small improvements
  │       └────────── major update: a big batch of new features (counts from 0 to 9)
  └────────────────── goes up by one when the major number would pass 9
```

- **Minor update (the last number)** goes up for small changes: bug fixes, polish, small additions. `2.0.0` → `2.0.1`.
- **Major update (the middle number)** goes up for a big update with new features, and the minor number starts again from 0. `2.0.1` → `2.1.0`. It counts from 0 up to 9.
- **The first number** only changes when the major number runs out: after `2.9.x` the next big update is `3.0.0`. Flare 2 is the native Rust rewrite of Flare 1.

## Keyboard shortcuts

| Key | What it does |
| --- | --- |
| Alt+Space | Open or close Flare (change it in Settings) |
| Win+V | Clipboard History |
| Hold Ctrl+Win, or Win+H | Dictation |
| Tab (in root search) | Ask AI about what you typed |
| Enter / Ctrl+Enter | Run the first / second action |
| Ctrl+K | Every action for the selected item |
| Esc | Go back, or close Flare |
| Ctrl+, | Settings |

## Where your data lives

Everything stays on your PC in `%APPDATA%\flare`: settings, clipboard history, notes, chats (`store`), Whisper and its models (`whisper`) and your script commands (`scripts`). API keys are encrypted with your Windows account. Nothing is sent anywhere except your AI requests, to the provider you picked, and Spotify requests, to Spotify, once you connect it.

## Built with

- [Rust](https://www.rust-lang.org/), [egui / eframe](https://github.com/emilk/egui) and [windows-rs](https://github.com/microsoft/windows-rs)
- [whisper.cpp](https://github.com/ggml-org/whisper.cpp) for dictation, downloaded on first use (MIT)
- [Phosphor Icons](https://phosphoricons.com/) (MIT)
- Emoji names from [Emojibase](https://emojibase.dev/) (MIT)
- [Rosé Pine](https://rosepinetheme.com/) colours (MIT)
- Inspired by [Raycast](https://www.raycast.com/)

## License

[MIT](LICENSE)
