<div align="center">
  <img src="src-tauri/icons/128x128.png" width="88" alt="">
  <h1>PinPane</h1>
  <p><strong>All your documents in one light window. Open, read, convert and edit them, in Arabic and English.</strong></p>
  <p><strong>English</strong> · <a href="README.ar.md">العربية</a></p>
  <p>
    <a href="https://github.com/Yasir-Alazmi/PinPane/releases/latest"><img src="https://img.shields.io/github/v/release/Yasir-Alazmi/PinPane?color=047857" alt="Latest release"></a>
    <a href="LICENSE"><img src="https://img.shields.io/badge/license-AGPL--3.0-047857" alt="License: AGPL-3.0"></a>
  </p>
  <p><a href="https://github.com/Yasir-Alazmi/PinPane/releases/latest"><strong>Download PinPane</strong></a></p>
  <img src="docs/images/start-en.webp" width="860" alt="The start page: the last file you read, your recent files and a folder, each with a picture of its content">
</div>

## What it does

- **Opens your files fast.** PDF, Excel, CSV, Markdown, JSON, text and pictures open right away, with no large office suite behind them. The Windows installer is under 10 MB. On our test PC, version 0.8.0 shows the first page of a PDF about 0.7 seconds after you start it, and uses about 90 MB of memory with no file open.
- **Shows your files, not a list of names.** The start page has your folders and recent files with a picture of what is inside, and takes you back to the page you reached.
- **Stays above your work.** Pin the window over any program, make it see-through, or let clicks pass through it.
- **Puts two files side by side**, of any type, in the same window.
- **Speaks Arabic properly.** The whole program is in Arabic and English, right to left where it should be, including tables and editing.
- **Keeps your files on your computer.** No account, no tracking. It goes online only to look for updates and to list and download add-ons.

<img src="docs/images/split-en.webp" width="860" alt="A table and a PDF side by side in one window">

## Edit a PDF

<img src="docs/images/edit-en.webp" width="860" alt="Editing a PDF: a highlighted line, a note in the margin and a signature, with the tools in one bar above the page">

Change words and pictures on the page, highlight, draw, add notes, fill in forms, sign, hide private details for good, and reorder pages. The original stays as it is until you save.

This needs the **PDF editor** add-on, on Windows only for now. Text is changed one line at a time and does not flow into the next line. The signature is one people can see, not a digital certificate.

## Convert while you drag

<img src="docs/images/wheel.webp" width="150" align="right" alt="The quick wheel, with a file in the middle and formats around it">

On Windows, hold `Alt` while you drag a file and a wheel opens around the pointer. The middle shows what is in the file. Drop it on a format to convert it, on X to cancel, or on the bin to send it to the Recycle Bin.

The new file is saved next to the original, and nothing is replaced. The wheel is off until you turn it on in **Settings → Quick wheel**.

<br clear="right">

## Which files

| Type | Files | Read | Edit |
| :--- | :--- | :---: | :---: |
| PDF | `.pdf` | ✓ | With an add-on (Windows) |
| Text and Markdown | `.md` `.txt` `.json` `.yaml` `.toml` `.log` `.ini` `.conf` | ✓ | ✓ |
| Spreadsheets | `.xlsx` `.xls` `.xlsm` `.xlsb` `.ods` `.csv` `.tsv` | ✓ | No |
| Word and PowerPoint | `.docx` `.doc` `.pptx` `.ppt` | With an add-on | No |
| Pictures | `.png` `.jpg` `.webp` `.gif` `.bmp` | ✓ | No |

Older `.doc` and `.ppt` files show their text only.

Add-ons are separate so that the program stays small. You install them from inside PinPane. The **Office file viewer** is open source; the **PDF editor** is a closed-source program that works offline.

## Download

Get it from the [latest release](https://github.com/Yasir-Alazmi/PinPane/releases/latest):

| System | File |
| :--- | :--- |
| Windows | `x64-setup.exe`, or the portable `.zip` that needs no installation |
| macOS | `aarch64.dmg` for Apple chips, `x64.dmg` for Intel |
| Linux | `.AppImage` or `.deb` |

**Windows may show a blue "Windows protected your PC" window**, because the installer does not have a paid Microsoft-trusted certificate yet. If you downloaded it from this page, choose **More info**, then **Run anyway**. Updates inside the program are signed and checked before they are installed.

Windows is where PinPane is tested most. The macOS and Linux versions have had much less testing, so reports about them help a lot.

## Useful shortcuts

| Keys | What happens |
| :--- | :--- |
| `Ctrl + K` | Search your files |
| `Ctrl + O` | Open a file |
| `Ctrl + F` | Find in the file |
| `Ctrl + E` | Start or end editing |
| `Ctrl + \` | Two files side by side |
| `Alt + Shift + P` | Show or hide PinPane from any program |
| `Alt + Shift + T` | Keep it above other windows |

The rest are in **Settings → Shortcuts**.

## Support the project

PinPane is made in the open, and there are several ways to help it:

- **[Sponsor it on GitHub](https://github.com/sponsors/Yasir-Alazmi)**, once or every month, to pay for the time it takes.
- **Give it a star** at the top of this page. It helps other people find it.
- **[Report a problem](https://github.com/Yasir-Alazmi/PinPane/issues)**, above all a file that opens wrong. Please don't attach private files.
- **Tell someone** who works with documents in Arabic and English.
- **Suggest a better word or a fix.** Open an issue. We cannot merge outside changes yet, and [CONTRIBUTING.md](CONTRIBUTING.md) says why and how to build PinPane.

Found a security problem? Please report it privately, as described in [SECURITY.md](SECURITY.md).

## License

PinPane is open source under [AGPL-3.0-only](LICENSE). The [add-on SDK](crates/pack-sdk) is MIT or Apache-2.0, so anyone can build an add-on with it. The PDF editor add-on is not part of this license. The name and logo have [their own rules](TRADEMARK.md), and the libraries it uses are listed in [NOTICE](NOTICE).
