//! Windows can accept a valid codex:// link while the running Store client
//! stays on the previous chat. Verify its toolbar and, when safe, invoke the
//! corresponding sidebar button. Never send keystrokes, edit a prompt or use
//! the clipboard. Do not inspect a window based on its caption alone.
use super::links::{Outcome, Request};
use crate::model::{Board, DisplayTask, Health, Kind};
use std::{
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::Duration,
};
use windows::{
    Win32::{
        Foundation::HWND as AutomationWindow,
        System::{
            Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
            Variant::VARIANT,
        },
        UI::Accessibility::*,
    },
    core::Result,
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, ERROR_SUCCESS, HWND, LPARAM},
    Storage::Packaging::Appx::GetApplicationUserModelId,
    System::{
        Com::*,
        Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION},
    },
    UI::WindowsAndMessaging::*,
};

const CODEX_APP: &str = "OpenAI.Codex_2p2nqsd0c76g0!App";

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub(super) enum MatchRule {
    Unique,
    VerifyOnly,
    OnlyRunning,
    Never,
}

impl MatchRule {
    fn confirmed_by_header(self, same: bool, rows: i32) -> bool {
        same && rows <= 1 && matches!(self, Self::Unique | Self::VerifyOnly)
    }

    fn may_select(self) -> bool {
        matches!(self, Self::Unique | Self::OnlyRunning)
    }
}

pub(super) fn match_rule(board: &Board, task: &DisplayTask, thread: &str) -> MatchRule {
    if board.health == Health::Offline || task.title.is_empty() || task.title.chars().count() >= 512
    {
        return MatchRule::Never;
    }
    // Event parsing and title lookup are independent. With incomplete logs,
    // allow a verified header but never infer a unique running row or click it.
    if board.health == Health::Partial {
        return if task.unique_index_title && board.report.index.is_none() {
            MatchRule::VerifyOnly
        } else {
            MatchRule::Never
        };
    }
    let mut rule = MatchRule::Unique;
    for other in &board.tasks {
        if other.title == task.title && other.id.split_once('/').is_some_and(|(t, _)| t != thread) {
            // A running status must also be visible on the actual sidebar row.
            if task.kind != Kind::Running || other.kind == Kind::Running {
                return MatchRule::Never;
            }
            rule = MatchRule::OnlyRunning;
        }
    }
    rule
}

pub(super) fn foreground() -> isize {
    unsafe { GetForegroundWindow() as isize }
}

fn is_client(hwnd: HWND) -> bool {
    let mut id = 0;
    let mut name = [0u16; 132];
    let mut len = name.len() as u32;
    // SAFETY: query only the package identity. The handle is private to this call.
    unsafe {
        GetWindowThreadProcessId(hwnd, &mut id);
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, id);
        if process.is_null() {
            return false;
        }
        let result = GetApplicationUserModelId(process, &mut len, name.as_mut_ptr());
        CloseHandle(process);
        result == ERROR_SUCCESS
            && len > 1
            && name[..len as usize - 1]
                .iter()
                .copied()
                .eq(CODEX_APP.encode_utf16())
    }
}

fn find_client() -> Option<HWND> {
    unsafe extern "system" fn collect(hwnd: HWND, data: LPARAM) -> i32 {
        let mut class = [0; 64];
        // SAFETY: synchronous enumeration, data points at the local result Vec.
        unsafe {
            if IsWindowVisible(hwnd) != 0 && GetWindow(hwnd, GW_OWNER).is_null() {
                let len = GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32);
                if class[..len as usize]
                    .iter()
                    .copied()
                    .eq("Chrome_WidgetWin_1".encode_utf16())
                    && is_client(hwnd)
                {
                    (*(data as *mut Vec<HWND>)).push(hwnd);
                }
            }
        }
        1
    }
    let mut found = Vec::<HWND>::new();
    unsafe { EnumWindows(Some(collect), (&mut found as *mut Vec<HWND>) as isize) };
    if found.len() == 1 {
        return found.first().copied();
    }
    found.into_iter().find(|h| *h as isize == foreground())
}

// Handle only user-initiated jumps. If focus has moved to another app while
// Windows was opening the URI, don't reclaim it on a delayed callback.
pub(super) fn confirm(
    request: &Request,
    origin: isize,
    outcome: Outcome,
    stop: &AtomicBool,
) -> Outcome {
    if outcome != Outcome::Accepted {
        return outcome;
    }
    // The shell runs in the opener's STA. Keep the UIA client on its own MTA.
    thread::scope(|scope| {
        scope
            .spawn(|| {
                if unsafe { CoInitializeEx(std::ptr::null(), COINIT_MULTITHREADED as u32) } < 0 {
                    return Outcome::Unconfirmed;
                }
                let outcome = activate(request, origin, stop);
                unsafe { CoUninitialize() };
                outcome
            })
            .join()
            .unwrap_or(Outcome::Unconfirmed)
    })
}

#[derive(Debug, Eq, PartialEq)]
enum Activation {
    Leave,
    Restore,
    Focus,
    Verify,
}

fn activation(origin: isize, active: isize, target: isize, minimized: bool) -> Activation {
    if origin == 0 || target == 0 || (active != origin && active != target) {
        Activation::Leave
    } else if minimized {
        Activation::Restore
    } else if active == target {
        Activation::Verify
    } else {
        Activation::Focus
    }
}

fn activate(request: &Request, origin: isize, stop: &AtomicBool) -> Outcome {
    let mut client = find_client();
    let cold = client.is_none();
    // A cold app may need several seconds to create its first native window.
    for _ in 0..40 {
        if client.is_some() || stop.load(Ordering::Relaxed) {
            break;
        }
        thread::sleep(Duration::from_millis(150));
        client = find_client();
    }
    let Some(hwnd) = client else {
        // Older/non-Store clients have only the URL protocol; don't try
        // automating an unverified window or infer a read receipt.
        return Outcome::Unconfirmed;
    };
    if stop.load(Ordering::Relaxed) || !is_client(hwnd) {
        return Outcome::Unconfirmed;
    }
    let target = hwnd as isize;
    let action = activation(origin, foreground(), target, unsafe { IsIconic(hwnd) } != 0);
    match action {
        Activation::Leave => return Outcome::Unconfirmed,
        Activation::Restore => unsafe {
            ShowWindowAsync(hwnd, SW_RESTORE);
            if foreground() == origin {
                SetForegroundWindow(hwnd);
            }
        },
        Activation::Focus => unsafe {
            if foreground() == origin {
                SetForegroundWindow(hwnd);
            }
        },
        Activation::Verify => {}
    }
    // The URI targets a verified UUID even if the title is unavailable. Bring
    // the client forward, but don't inspect its UI or mark anything read.
    if request.match_rule == MatchRule::Never {
        return Outcome::Unconfirmed;
    }
    thread::sleep(Duration::from_millis(350));
    // A visible WebView can still own the foreground after Windows accepts
    // the URI. Try the verified top-level window once, never a chat input.
    if matches!(action, Activation::Focus | Activation::Restore)
        && foreground() == origin
        && !stop.load(Ordering::Relaxed)
    {
        let _ = focus_client(hwnd, origin, stop);
        thread::sleep(Duration::from_millis(140));
    }
    for attempt in 0..=if cold { 8 } else { 4 } {
        if attempt > 0 {
            thread::sleep(Duration::from_millis(240));
        }
        if stop.load(Ordering::Relaxed) || foreground() != hwnd as isize || !is_client(hwnd) {
            break;
        }
        match unsafe { verify_or_select(hwnd, request, stop) } {
            // UI Automation can take time even for a header match. Do not
            // acknowledge the task if focus was lost during that query.
            Ok(Some(true)) => {
                if !stop.load(Ordering::Relaxed) && is_client(hwnd) && foreground() == target {
                    return Outcome::Accepted;
                }
                break;
            }
            Ok(Some(false)) | Err(_) => break,
            Ok(None) => continue, // Still loading. Never invoke a button twice.
        }
    }
    Outcome::Unconfirmed
}

fn automation() -> Result<IUIAutomation2> {
    // SAFETY: called on the confirmation thread inside its COM apartment.
    unsafe {
        let ui: IUIAutomation2 = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)?;
        ui.SetConnectionTimeout(800)?;
        ui.SetTransactionTimeout(950)?;
        Ok(ui)
    }
}

fn focus_client(hwnd: HWND, origin: isize, stop: &AtomicBool) -> Result<()> {
    if !is_client(hwnd) {
        return Ok(());
    }
    // SAFETY: use only the verified top-level HWND. UIA calls can block, so
    // re-check ownership, foreground and cancellation immediately before use.
    unsafe {
        let ui = automation()?;
        let root = ui.ElementFromHandle(AutomationWindow(hwnd))?;
        if root.CurrentIsEnabled()?.as_bool()
            && !root.CurrentIsOffscreen()?.as_bool()
            && IsIconic(hwnd) == 0
            && GetLastActivePopup(hwnd) == hwnd
            && is_client(hwnd)
            && !stop.load(Ordering::Relaxed)
            && foreground() == origin
        {
            root.SetFocus()?;
        }
    }
    Ok(())
}

unsafe fn in_header(
    root: &IUIAutomationElement,
    toolbar: &IUIAutomationCondition,
    title: &IUIAutomationCondition,
) -> Result<bool> {
    unsafe {
        let top = root.CurrentBoundingRectangle()?.top;
        let bars = root.FindAll(TreeScope_Descendants, toolbar)?;
        for i in 0..bars.Length()? {
            let bar = bars.GetElement(i)?;
            if bar.CurrentBoundingRectangle()?.top - top > 180 {
                continue;
            }
            let matches = bar.FindAll(TreeScope_Descendants, title)?;
            for j in 0..matches.Length()? {
                let item = matches.GetElement(j)?;
                if item.CurrentControlType()? == UIA_ButtonControlTypeId
                    && !item.CurrentIsOffscreen()?.as_bool()
                {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }
}

// SAFETY: called on a COM-initialized MTA thread. All UIA objects are released
// before CoUninitialize. Names are compared as values, never selector strings.
unsafe fn verify_or_select(
    hwnd: HWND,
    request: &Request,
    stop: &AtomicBool,
) -> Result<Option<bool>> {
    unsafe {
        let ui = automation()?;
        let root = ui.ElementFromHandle(AutomationWindow(hwnd))?;
        let by_type = |role: UIA_CONTROLTYPE_ID| {
            ui.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(role.0))
        };
        let named =
            ui.CreatePropertyCondition(UIA_NamePropertyId, &VARIANT::from(request.title.as_str()))?;
        let toolbar = by_type(UIA_ToolBarControlTypeId)?;
        let rows = ui.CreateAndCondition(&named, &by_type(UIA_ListItemControlTypeId)?)?;
        let items = root.FindAll(TreeScope_Descendants, &rows)?;
        let same = in_header(&root, &toolbar, &named)?;
        let count = items.Length()?;
        if request.match_rule.confirmed_by_header(same, count) {
            return Ok(Some(true));
        }
        if count == 0 || !request.match_rule.may_select() {
            return Ok(None);
        }
        if count != 1 {
            return Ok(Some(false));
        }
        let row = items.GetElement(0)?;
        let window = root.CurrentBoundingRectangle()?;
        let rect = row.CurrentBoundingRectangle()?;
        // Require a left-hand sidebar list item, not a button in the chat body.
        if row.CurrentIsOffscreen()?.as_bool()
            || rect.top < window.top
            || rect.bottom > window.bottom
            || rect.bottom <= rect.top
            || rect.left < window.left
            || (rect.left - window.left) * 5 > window.right - window.left
            || rect.right - rect.left > (window.right - window.left) / 2
            || rect.right <= rect.left
        {
            return Ok(Some(false));
        }
        if request.match_rule == MatchRule::OnlyRunning {
            let status =
                row.FindAll(TreeScope_Descendants, &by_type(UIA_StatusBarControlTypeId)?)?;
            if status.Length()? != 1
                || !matches!(
                    status.GetElement(0)?.CurrentName()?.to_string().as_str(),
                    "正在处理"
                        | "执行中"
                        | "正在运行"
                        | "正在工作"
                        | "Working"
                        | "Running"
                        | "In progress"
                )
            {
                return Ok(Some(false));
            }
        }
        let target = ui.CreateAndCondition(&named, &by_type(UIA_ButtonControlTypeId)?)?;
        let buttons = row.FindAll(TreeScope_Descendants, &target)?;
        if buttons.Length()? != 1 {
            return Ok(Some(false));
        }
        let button = buttons.GetElement(0)?;
        let invoke: IUIAutomationInvokePattern = button.GetCurrentPatternAs(UIA_InvokePatternId)?;
        if button.CurrentIsOffscreen()?.as_bool()
            || !button.CurrentIsEnabled()?.as_bool()
            || button.CurrentName()? != request.title.as_str()
            || stop.load(Ordering::Relaxed)
            || !is_client(hwnd)
            || foreground() != hwnd as isize
        {
            return Ok(Some(false));
        }
        invoke.Invoke()?;
        for _ in 0..7 {
            thread::sleep(Duration::from_millis(100));
            if stop.load(Ordering::Relaxed) || foreground() != hwnd as isize {
                return Ok(Some(false));
            }
            if in_header(&root, &toolbar, &named)? && foreground() == hwnd as isize {
                return Ok(Some(true));
            }
        }
        Ok(Some(false))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn partial_logs_allow_confirmation_but_never_sidebar_invocation() {
        use MatchRule::*;
        assert!(VerifyOnly.confirmed_by_header(true, 0));
        assert!(VerifyOnly.confirmed_by_header(true, 1));
        assert!(!VerifyOnly.confirmed_by_header(false, 1));
        assert!(!VerifyOnly.confirmed_by_header(true, 2));
        assert!(!OnlyRunning.confirmed_by_header(true, 1));
        assert!(!Never.confirmed_by_header(true, 1));
        assert!(!VerifyOnly.may_select() && !Never.may_select());
        assert!(Unique.may_select() && OnlyRunning.may_select());
    }

    #[test]
    fn cold_minimized_and_interrupted_foreground_transitions() {
        use Activation::*;
        // The launcher owns window 1, Codex owns 2, a different app owns 3.
        assert_eq!(activation(1, 1, 0, false), Leave);
        assert_eq!(activation(1, 1, 2, false), Focus);
        assert_eq!(activation(1, 1, 2, true), Restore);
        assert_eq!(activation(1, 2, 2, false), Verify);
        assert_eq!(activation(1, 3, 2, false), Leave);
        assert_eq!(activation(1, 3, 2, true), Leave);
        assert_eq!(activation(1, 0, 2, true), Leave);
    }
}
