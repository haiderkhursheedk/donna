# Nudge Notch

A Windows 11 follow-up assistant with a top-center notch. The notch expands into a capture form, a local inbox, or a due reminder. React renders the interface. Rust and Tauri 2 manage the native overlay, shortcut, system tray, and local JSON storage.

## Run from source

Install Node.js, Rust 1.90 or newer with the MSVC toolchain, the Visual Studio **Desktop development with C++** workload, and Microsoft Edge WebView2. See the [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/) for Windows setup.

    npm install
    npm run tauri dev

To create a Windows installer, run **npm run tauri build**. Tauri writes the NSIS installer under **src-tauri/target/release/bundle/nsis/**.

## Try a reminder

1. Hover over or click the pill to open the **Follow-up Inbox**. Use **All**, **Work**, **Personal**, or **Other** to filter the checklist. Choose **+** to create a commitment, or click the circle beside a commitment to complete it. Move the mouse off the panel or click elsewhere to collapse the notch. A draft stays available when you reopen the form or edit the same reminder.
2. Select a passage in another app, press **Ctrl + Shift** by themselves, then release both keys. When the app exposes the selection to Windows, Nudge fills the capture form. A phrase such as **Send the deck tomorrow at 4** also suggests a time for you to review. If nothing comes through, copy and paste the text or choose **+ New** to type it directly.
3. Choose a reminder time and category, then select **Save**. The capture form collapses after saving.
4. The notch expands when the reminder is due. Choose **Done**, **Snooze 15 min**, or collapse it to hide the item for one minute. Use **Edit** in the inbox to change a commitment or reschedule it, and **Undo** within 10 seconds to restore the last completed item.

Choose the microphone button in the commitment form to open Windows Voice Typing. Windows uses online speech recognition and enters the text at the cursor. Review it before saving.

The notch hides automatically while a foreground app fills a monitor, and due reminders wait until you exit full-screen mode.

The app must remain running. A reminder waits while you are editing or viewing the inbox. On restart, overdue items are eligible immediately. Pending commitments are stored under the app's local data directory (**%LOCALAPPDATA%\com.nudgenotch.desktop\commitments.json** on Windows). To exit, use **Quit Nudge Notch** in the Windows notification area.

Selection capture uses Windows UI Automation. It needs no per-app connection for text exposed by sites or apps such as Gmail, WhatsApp, or Calendar. Coverage varies by browser and app controls. The shortcut reads only the selected text, and it stays in the draft until you save it to the local inbox.
"# donna" 
