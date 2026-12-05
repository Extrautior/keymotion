<p align="center">
  <img src="app/public/app-icon.svg" width="88" height="88" alt="Keymotion logo">
</p>

<h1 align="center">Keymotion</h1>

<p align="center">
  A free, open-source Windows app for the AJAZZ AK980 PRO keyboard (also sold as AK980 V2):<br>
  lighting, key mapping, macros and your own GIFs on its little screen. No AJAZZ software needed.<br>
  Plus music mode, game sessions with League of Legends lights, profiles by app and lights for AI coding agents.
</p>

<p align="center">
  <b>Have another keyboard?</b> Several from AULA, AJAZZ and LangTu could come next.<br>
  <a href="#supported-keyboards">Is yours on the list?</a> Plug it in with Keymotion open and tell us what it finds.
</p>

<p align="center">
  <b>English</b> · <a href="README.tr.md">Türkçe</a> · <a href="README.ru.md">Русский</a> · <a href="README.zh-CN.md">简体中文</a>
</p>

<p align="center">
  <b>
    <a href="https://cebersaban44-rgb.github.io/keymotion/">User guide</a> ·
    <a href="https://github.com/cebersaban44-rgb/keymotion/releases">Release notes</a> ·
    <a href="https://github.com/cebersaban44-rgb/keymotion/discussions/categories/q-a">Questions</a>
  </b>
</p>

<p align="center">
  <a href="https://github.com/cebersaban44-rgb/keymotion/releases/latest"><img src="docs/images/download-windows.png" height="56" alt="Download from GitHub: the installer, Windows 10 and 11, 64-bit"></a>
  &nbsp;
  <a href="https://apps.microsoft.com/detail/9NL03GDZZ0ZS?referrer=appbadge&amp;mode=full"><picture><source media="(prefers-color-scheme: dark)" srcset="https://get.microsoft.com/images/en-us%20light.svg"><img src="https://get.microsoft.com/images/en-us%20dark.svg" height="56" alt="Get it from Microsoft"></picture></a>
</p>

<p align="center">
  <sub>Free · Unofficial, not affiliated with AJAZZ · The same app either way: Microsoft signs the Store copy, while the GitHub installer isn't code-signed yet, so Windows may warn before it runs: <a href="#download-and-install">which to choose</a></sub>
</p>

<p align="center">
  <a href="https://github.com/cebersaban44-rgb/keymotion/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/cebersaban44-rgb/keymotion?label=release&color=d65f12"></a>
  <a href="https://github.com/cebersaban44-rgb/keymotion/releases"><img alt="Downloads" src="https://img.shields.io/github/downloads/cebersaban44-rgb/keymotion/total?color=4c1"></a>
  <img alt="Windows 10 and 11" src="https://img.shields.io/badge/Windows-10%20%7C%2011-555b6e">
  <a href="#license"><img alt="License: MIT or Apache-2.0" src="https://img.shields.io/badge/license-MIT%20or%20Apache--2.0-007ec6"></a>
</p>

<p align="center">
  <img src="docs/images/keymotion-loop.webp" width="800" alt="Keymotion's logo turns into the same animation on the keyboard's screen, the keys light up under a typing hand, and the screen shows a Now playing card">
  <br>
  <sub>Keyboard scenes rendered with AI; the app's pages and what the keyboard's screen shows are real.</sub>
  <br>
  <b>The 49-second video with sound: <a href="https://youtu.be/7IcBu2ERSzA">on YouTube</a></b>
</p>

<p align="center">
  <img src="docs/images/hero-dark.webp" width="900" alt="The AJAZZ AK980 PRO keyboard next to Keymotion's Overview page">
</p>

## Supported keyboards

Keymotion is tested on the AJAZZ AK980 PRO. Other keyboards built on the same platform could come next, and if you have one, you can help add it.

### Tested and working

| | Keyboard | USB cable | 2.4 GHz receiver | Bluetooth |
|---|---|---|---|---|
| <img src="docs/images/ajazz-ak980-pro.webp" width="170" alt="AJAZZ AK980 PRO"> | **AJAZZ AK980 PRO**<br>also sold as AK980 V2 | Everything | Typing, media keys and the knob | Typing, media keys, the knob and the battery level |

Settings travel over the USB cable: that is how the keyboard is built.

> [!NOTE]
> AJAZZ's newest firmware for the AK980 PRO, 3.01 ("AK980 Led v2 Firmware 769"), uses a different set of commands. Keymotion supports it in beta over the USB cable: the support is new and still being tested, and an optional [test guide](https://cebersaban44-rgb.github.io/keymotion/help/keyboards/#the-test-guide) in the app helps us check it. AJAZZ offers no way back to the older firmware, so don't install it just for Keymotion. [More in the FAQ](https://cebersaban44-rgb.github.io/keymotion/help/faq/#should-i-install-ajazzs-newest-firmware).

> [!NOTE]
> The **AJAZZ AK980 V2 PRO**, which calls itself "AJAZZ AK980 V2 PRO" over USB, is another keyboard than the AK980 PRO, with the same commands as firmware 3.01. Keymotion supports it in beta over the USB cable. Nobody has tried it on one yet, and the optional [test guide](https://cebersaban44-rgb.github.io/keymotion/help/keyboards/#the-test-guide) in the app helps us check it. [What works](https://cebersaban44-rgb.github.io/keymotion/help/keyboards/#ak980-v2-pro-beta).

### Same platform, not tested yet

According to other open-source projects that measured them on real keyboards, these appear to use the same commands as the AK980 PRO. Keymotion doesn't work with them yet: a keyboard is added only after someone has tried it, because the limits that keep it safe differ from model to model.

Have one? Here's how to help:

1. [Download Keymotion](https://github.com/cebersaban44-rgb/keymotion/releases/latest) and connect the keyboard with its USB cable.
2. If Keymotion says **This keyboard isn't supported yet**, select **Request support**. It copies the keyboard's details and writes nothing to the keyboard.
3. Select **Tell us** next to your keyboard below and paste the details. With them we can prepare a test build for you to try.

| Keyboard | Screen | Status | Have one? |
|---|---|---|---|
| **AULA F108 Pro**<br><sub>also EPOMAKER x AULA F108 Pro · the closest relative</sub> | 240×135 | Not tested yet | [Tell us][f108] |
| **AULA NOVA75** | 240×135 | Not tested yet | [Tell us][nova75] |
| **AULA F75 Max**<br><sub>also EPOMAKER x AULA F75 Max</sub> | 128×128 | Not tested yet | [Tell us][f75max] |
| **AULA EA75 Max** | 135×240, upright | Not tested yet | [Tell us][ea75max] |
| **AULA S75 Pro** | 135×240, upright | Not tested yet | [Tell us][s75pro] |
| **AULA F98 Pro** | 1.14 inch | Not tested yet | [Tell us][f98pro] |
| **AJAZZ AK820 Pro**<br><sub>the version with the SONiX program; also EPOMAKER AK820 Pro</sub> | 128×128 | Not tested yet | [Tell us][ak820pro] |
| **AJAZZ AK820 MAX / MAX PLUS**<br><sub>the version with a SONiX screen</sub> | 128×128 | Not tested yet | [Tell us][ak820max] |
| **AJAZZ AK35I V3 MAX** | 240×135 | Not tested yet | [Tell us][ak35i] |
| **AJAZZ AKS075** | 128×128 | Not tested yet | [Tell us][aks075] |
| **AJAZZ AK650 / AK650 Pro** | 0.85 inch | Not tested yet | [Tell us][ak650] |
| **AJAZZ AK980**<br><sub>without a screen</sub> | None | Not tested yet | [Tell us][ak980] |
| **LangTu LT-104** | 160×80 | Not tested yet | [Tell us][lt104] |

Not on the list? Plug it in anyway and [tell us about it](https://github.com/cebersaban44-rgb/keymotion/issues/new?template=keyboard.yml). The [supported keyboards page](https://cebersaban44-rgb.github.io/keymotion/help/keyboards/) has what is known about each model, the keyboards that look alike but are different inside, and how a keyboard moves from **Not tested yet** to **Works**.

<sub>What we know about these keyboards comes from other open-source projects that measured them, among them OpenKey, sonix-keyboard-studio, ak820pro-modder and OpenRGB. Product names are used only to say which hardware this is about; Keymotion isn't affiliated with any of these brands.</sub>

[f108]: https://github.com/cebersaban44-rgb/keymotion/issues/new?template=keyboard.yml&title=%5BKeyboard%5D+AULA+F108+Pro&model=AULA+F108+Pro
[nova75]: https://github.com/cebersaban44-rgb/keymotion/issues/new?template=keyboard.yml&title=%5BKeyboard%5D+AULA+NOVA75&model=AULA+NOVA75
[f75max]: https://github.com/cebersaban44-rgb/keymotion/issues/new?template=keyboard.yml&title=%5BKeyboard%5D+AULA+F75+Max&model=AULA+F75+Max
[ea75max]: https://github.com/cebersaban44-rgb/keymotion/issues/new?template=keyboard.yml&title=%5BKeyboard%5D+AULA+EA75+Max&model=AULA+EA75+Max
[s75pro]: https://github.com/cebersaban44-rgb/keymotion/issues/new?template=keyboard.yml&title=%5BKeyboard%5D+AULA+S75+Pro&model=AULA+S75+Pro
[f98pro]: https://github.com/cebersaban44-rgb/keymotion/issues/new?template=keyboard.yml&title=%5BKeyboard%5D+AULA+F98+Pro&model=AULA+F98+Pro
[ak820pro]: https://github.com/cebersaban44-rgb/keymotion/issues/new?template=keyboard.yml&title=%5BKeyboard%5D+AJAZZ+AK820+Pro&model=AJAZZ+AK820+Pro
[ak820max]: https://github.com/cebersaban44-rgb/keymotion/issues/new?template=keyboard.yml&title=%5BKeyboard%5D+AJAZZ+AK820+MAX&model=AJAZZ+AK820+MAX
[ak35i]: https://github.com/cebersaban44-rgb/keymotion/issues/new?template=keyboard.yml&title=%5BKeyboard%5D+AJAZZ+AK35I+V3+MAX&model=AJAZZ+AK35I+V3+MAX
[aks075]: https://github.com/cebersaban44-rgb/keymotion/issues/new?template=keyboard.yml&title=%5BKeyboard%5D+AJAZZ+AKS075&model=AJAZZ+AKS075
[ak650]: https://github.com/cebersaban44-rgb/keymotion/issues/new?template=keyboard.yml&title=%5BKeyboard%5D+AJAZZ+AK650&model=AJAZZ+AK650
[ak980]: https://github.com/cebersaban44-rgb/keymotion/issues/new?template=keyboard.yml&title=%5BKeyboard%5D+AJAZZ+AK980+%28no+screen%29&model=AJAZZ+AK980+%28no+screen%29
[lt104]: https://github.com/cebersaban44-rgb/keymotion/issues/new?template=keyboard.yml&title=%5BKeyboard%5D+LangTu+LT-104&model=LangTu+LT-104

## What it does

| | |
|---|---|
| <img src="docs/images/features/lighting.webp" width="240" alt="Changing the lighting effect"> | **Lighting**<br>The keyboard's 19 effects, a color for every key, and a live mirror of what the keys show. |
| <img src="docs/images/features/key-mapping.webp" width="240" alt="Assigning a key"> | **Key mapping**<br>Change any key on the base and Fn layers: shortcuts, media keys, mouse buttons. |
| <img src="docs/images/features/macros.webp" width="240" alt="Editing a macro"> | **Macros**<br>Record a sequence by pressing keys, then edit each step and its timing. |
| <img src="docs/images/features/screen.webp" width="240" alt="Preparing a picture for the keyboard's screen"> | **Screen studio**<br>Put images, GIFs, videos and text cards on the 240×135 screen. |
| <img src="docs/images/features/live-screen.webp" width="240" alt="Live cards on the screen"> | **Live screen**<br>Cards that update on their own: the song that is playing, your next meeting, the focus timer. |
| <img src="docs/images/features/focus.webp" width="240" alt="The focus timer on the keys"> | **Focus and reminders**<br>A focus timer, reminders and system gauges that light up on the keys. |
| <img src="docs/images/features/music.webp" width="240" alt="Music mode: the key lights follow the sound as bars, a beat, a level band and waves"> | **Music mode**<br>Key lights that move with the sound your PC plays: bars from bass to treble, a pulse on each beat, a band of loudness, or waves. Nothing is recorded and the microphone isn't used. |
| <img src="docs/images/features/game-session.webp" width="240" alt="League of Legends lights: health recedes across the keys and mana empties on the F keys"> | **Game session**<br>Notices when you play: a card on the screen when a game starts and a summary when it ends, and the game's keys lit. In League of Legends, your health, mana and the match's events show on the keys. |
| <img src="docs/images/features/profiles.webp" width="240" alt="Linking every game and a program to their own profiles"> | **Profiles by app**<br>Keep lighting, keys and macros as profiles. Each program, or every game, switches to its own when it comes to the front. |
| <img src="docs/images/features/ai-agents.webp" width="240" alt="An AI agent's card on the keyboard's screen: Tests, All 214 passed, Ready to merge"> | **AI coding agents**<br>Claude Code and Codex tell you with light when they finish, wait for your approval or run into an error; an agent can also write on the keys or send a card to the screen. [More below](#ai-coding-agents). |

The [user guide](https://cebersaban44-rgb.github.io/keymotion/) goes through every page of the app.

## AI coding agents

When Claude Code or Codex finishes a task, waits for your approval or runs into an error, your keyboard can tell you with light. An agent can also light keys its own way: a word on the letter keys, a progress bar on the F row. You turn it on once, under **Tools › AI agents**: Keymotion shows what it will add to each coding app and connects them after you approve.

Agents talk to Keymotion through `keymotion-cli`, a command-line tool that comes with the app. It never opens the keyboard itself, works only for your Windows user on this computer, and does nothing until you turn agent access on. Read more in the [AI agents guide](https://cebersaban44-rgb.github.io/keymotion/guide/ai-agents/); the commands are on the [Agent command line](https://cebersaban44-rgb.github.io/keymotion/developers/agent-cli/) page.

## Download and install

Keymotion comes two ways. It is the same app, with the same version and the same release notes, for Windows 10 and 11 (64-bit). Install one of them.

| | Microsoft Store | GitHub |
|---|---|---|
| Get it | [Keymotion in the Microsoft Store](https://apps.microsoft.com/detail/9NL03GDZZ0ZS?referrer=appbadge&mode=full) | `Keymotion_<version>_x64-setup.exe` from the [latest release](https://github.com/cebersaban44-rgb/keymotion/releases/latest) |
| Signed | Yes, by Microsoft: Windows installs it without a warning | Not yet: Windows may warn before it runs |
| Updates | The Microsoft Store | Keymotion checks GitHub and asks before installing |
| Test versions | No | Yes |

We suggest the Microsoft Store. Choose GitHub if your computer has no Microsoft Store (Windows LTSC, or a work PC where it is turned off), or to try test versions.

**From the Microsoft Store**

1. Open [Keymotion in the Microsoft Store](https://apps.microsoft.com/detail/9NL03GDZZ0ZS?referrer=appbadge&mode=full) and select **Get**.
2. Connect the keyboard with the USB cable and set the switch on its back to the middle (USB).

**From GitHub**

1. Download the installer, `Keymotion_<version>_x64-setup.exe`, from the [latest release](https://github.com/cebersaban44-rgb/keymotion/releases/latest). The release page lists its SHA-256.
2. Run it and follow the steps.
3. Connect the keyboard with the USB cable and set the switch on its back to the middle (USB).

> [!NOTE]
> The GitHub installer isn't signed yet, so Windows may say "Windows protected your PC". Select **More info**, then **Run anyway**. If Smart App Control is on, Windows may block it outright; the Microsoft Store copy installs without either. See the [code signing policy](#code-signing-policy).

Good to know before you install:

- Keymotion is unofficial. It isn't made, endorsed or supported by AJAZZ.
- Both are built by GitHub Actions from the code in this repository: the installer, whose SHA-256 the release page lists, and the Microsoft Store package, which Microsoft checks and signs.
- On VirusTotal, 70 of 71 antivirus engines find nothing in the 0.1.0 installer. One machine-learning engine flags it as a new, unsigned file; we've reported it as a false positive. [Details](https://cebersaban44-rgb.github.io/keymotion/about/code-signing/#antivirus-scans).
- It collects no usage data, and it never updates the keyboard's firmware.

Updates: the Microsoft Store updates its copy. The copy from GitHub checks GitHub for a new version once a day and asks before installing it; you can turn the check off in Settings.

## Safety

Keymotion only sends commands that were measured on a real keyboard, and firmware and bootloader updates are blocked in the code. Lighting, key assignments, macros and screen pictures are saved in the keyboard's memory, and you can always go back: [If something goes wrong](https://cebersaban44-rgb.github.io/keymotion/help/recovery/) shows how.

## Privacy

Keymotion collects nothing about you. It goes online for two things only: your calendar, if you add one, and a daily update check on GitHub, which you can turn off. Read the [privacy policy](PRIVACY.md).

## How Keymotion is made

I made Keymotion with Claude, an AI coding assistant. Claude wrote most of the code; I decided what it should do and tried every feature on my own AK980 PRO before it went in. Every change goes through a pull request and the automatic checks. Everything that talks to the keyboard was measured on the real keyboard first, and commands that could harm it are blocked in the code.

## Code signing policy

The installer on GitHub isn't signed yet. SignPath Foundation, which signs open-source projects for free, declined our application of 15 November 2026 for now because the project is still new; we'll apply again. Keymotion is also in the [Microsoft Store](https://apps.microsoft.com/detail/9NL03GDZZ0ZS?referrer=appbadge&mode=full), where Microsoft signs it.

- Releases are built from this repository by GitHub Actions ([release workflow](.github/workflows/release.yml)).
- Committers and reviewers: [@cebersaban44-rgb](https://github.com/cebersaban44-rgb)
- Approvers: [@cebersaban44-rgb](https://github.com/cebersaban44-rgb)
- Privacy: see the [privacy policy](PRIVACY.md).

The full policy: [Code signing policy](https://cebersaban44-rgb.github.io/keymotion/about/code-signing/).

## Contributing

Bug reports, keyboard requests and ideas are welcome:

- [Report a bug](https://github.com/cebersaban44-rgb/keymotion/issues/new?template=bug.yml)
- [Ask for another keyboard](https://github.com/cebersaban44-rgb/keymotion/issues/new?template=keyboard.yml)
- [Questions and ideas](https://github.com/cebersaban44-rgb/keymotion/discussions)
- [Report a security problem privately](SECURITY.md)

Before you open a pull request, read [CONTRIBUTING.md](CONTRIBUTING.md).

## License

Keymotion is licensed under either of the [Apache License, Version 2.0](LICENSE-APACHE) or the [MIT license](LICENSE-MIT), at your option. Third-party software in the app is listed in [app/public/third-party-notices.txt](app/public/third-party-notices.txt).

Keymotion is an independent project. It is not affiliated with, endorsed by or supported by AJAZZ, AULA or any other keyboard brand named here. Product names are used only to say which hardware this software works with. See [NOTICE](NOTICE).

Keymotion isn't endorsed by Riot Games and doesn't reflect the views or opinions of Riot Games or anyone officially involved in producing or managing Riot Games properties. Riot Games, and all associated properties are trademarks or registered trademarks of Riot Games, Inc.
