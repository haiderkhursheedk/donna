import { useEffect, useEffectEvent, useRef, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { invoke } from '@tauri-apps/api/core';
import { getCurrentWebviewWindow } from '@tauri-apps/api/webviewWindow';
import { localDateTime, nextReminder, reminderTime, suggestCommitment } from './schedule.js';
import './styles.css';

const dateFormat = new Intl.DateTimeFormat(undefined, { dateStyle: 'medium', timeStyle: 'short' });
const inboxDateFormat = new Intl.DateTimeFormat(undefined, {
  month: 'short', day: 'numeric', hour: 'numeric', minute: '2-digit',
});
const categories = { work: 'Work', personal: 'Personal', other: 'Other' };
const POINTER_LEAVE_GRACE_MS = 220;

const icons = {
  inbox: 'M3 10l3-5h8l3 5v5H3z M3 10h4l1.2 2h3.6l1.2-2h4',
  new: 'M10 4v12 M4 10h12',
  bell: 'M6 8a4 4 0 0 1 8 0v3l1.5 2H4.5L6 11z M8.5 16h3',
  clock: 'M10 6v4l2.5 1.5 M16 10a6 6 0 1 1-12 0 6 6 0 0 1 12 0Z',
  check: 'm4.5 10 3.5 3.5 7.5-7.5',
  collapse: 'm6 12 4-4 4 4',
  mic: 'M8 5a2 2 0 1 1 4 0v4a2 2 0 1 1-4 0z M5.5 9a4.5 4.5 0 0 0 9 0 M10 13.5V17 M7.5 17h5',
  edit: 'm13 4 3 3-8 8-4 1 1-4z M11.5 5.5l3 3',
};

const reminderChoices = [
  ['1', '1 min'], ['15', '15 min'], ['60', '1 hour'], ['tomorrow', 'Tomorrow 9 AM'], ['custom', 'Custom'],
];

function Icon({ name }) {
  return (
    <svg className="icon" width="18" height="18" viewBox="0 0 20 20" fill="none" aria-hidden="true">
      <path d={icons[name]} stroke="currentColor" strokeWidth="1.65" strokeLinecap="round" strokeLinejoin="round" />
    </svg>
  );
}

function App() {
  const [view, setView] = useState({ mode: 'idle' });
  const { mode, editing } = view;
  const [items, setItems] = useState([]);
  const [filter, setFilter] = useState('all');
  const [category, setCategory] = useState(null);
  const [shortcut, setShortcut] = useState(false);
  const [focusMode, setFocusMode] = useState(false);
  const [now, setNow] = useState(Date.now);
  const [dismissed, setDismissed] = useState({});
  const [activeId, setActiveId] = useState(null);
  const [text, setText] = useState('');
  const [selection, setSelection] = useState(null);
  const [suggested, setSuggested] = useState(null);
  const [time, setTime] = useState('15');
  const [custom, setCustom] = useState('');
  const [feedback, setFeedback] = useState('');
  const [loadError, setLoadError] = useState('');
  const [busy, setBusy] = useState(false);
  const [undo, setUndo] = useState(null);
  const [voicePending, setVoicePending] = useState(false);
  const [pointerAway, setPointerAway] = useState(false);
  const input = useRef(null);
  const heading = useRef(null);
  const pill = useRef(null);
  const panel = useRef(null);
  const draft = useRef({ text: '', editing: false });
  const parkedEdit = useRef(null);
  const quietUntil = useRef(0);

  const active = items.find((item) => item.id === activeId);
  const visibleItems = filter === 'all' ? items : items.filter((item) => item.category === filter);
  const draftCategory = category ?? (filter === 'all' ? 'other' : filter);

  const dismissOutside = useEffectEvent(() => {
    if (mode === 'idle' || focusMode) return;
    // Leave time to interact with the underlying app before a due reminder can reopen.
    quietUntil.current = Date.now() + (mode === 'reminder' ? 60_000 : 5_000);
    if (editing) {
      parkedEdit.current = { id: editing.id, text, time, custom, category: draftCategory };
      clearDraft();
    }
    open('idle');
  });

  useEffect(() => {
    draft.current = { text, editing: !!editing };
  }, [text, editing]);

  function useSelection(captured) {
    const suggestion = suggestCommitment(captured);
    setSelection(null);
    setText(suggestion?.text ?? captured);
    if (suggestion) {
      const date = localDateTime(suggestion.dueAt);
      setCustom(date);
      setTime('custom');
      setSuggested(date);
    } else {
      setSuggested(null);
    }
  }

  useEffect(() => {
    let focusEventReceived = false;
    invoke('load_inbox').then(({ items, shortcutAvailable, focusMode }) => {
      setItems(items);
      setShortcut(shortcutAvailable);
      if (!focusEventReceived) setFocusMode(focusMode);
    }).catch((error) => {
      setLoadError(String(error));
      setView({ mode: 'inbox' });
    });
    const ticker = setInterval(() => setNow(Date.now()), 1_000);
    const window = getCurrentWebviewWindow();
    const actions = window.listen('notch-action', ({ payload }) => {
      if (payload !== 'capture' && payload !== 'inbox') return;
      setFeedback('');
      setView((current) => current.editing ? current : { mode: payload });
    });
    const selections = window.listen('notch-selection', ({ payload }) => {
      const captured = typeof payload === 'string' && payload ? payload : null;
      setFeedback('');
      if (draft.current.editing) return;
      if (captured && !draft.current.text.trim()) useSelection(captured);
      else setSelection(captured);
      setView({ mode: 'capture' });
    });
    const fullscreen = window.listen('notch-focus-mode', ({ payload }) => {
      focusEventReceived = true;
      setFocusMode(payload);
      setNow(Date.now());
    });
    const outside = window.listen('notch-outside-click', () => dismissOutside());
    const subscriptions = [actions, selections, fullscreen, outside];
    for (const subscription of subscriptions) {
      subscription.catch((error) => setFeedback(String(error)));
    }
    return () => {
      clearInterval(ticker);
      for (const subscription of subscriptions) {
        subscription.then((unlisten) => unlisten()).catch(() => { });
      }
    };
  }, []);

  useEffect(() => {
    setPointerAway(false);
    if (focusMode) return;
    let current = true;
    const target = view.mode;
    const activate = target === 'capture' || (target === 'inbox' && !view.passive);
    invoke('set_notch', { mode: target, activate }).then(() => {
      if (!current) return;
      if (target === 'capture') input.current?.focus();
      if (target === 'inbox' && activate) heading.current?.focus();
      if (target === 'inbox' && view.passive && !panel.current?.matches(':hover')) {
        setPointerAway(true);
      }
      if (target === 'idle' && document.hasFocus()) pill.current?.focus();
    }).catch((error) => {
      if (current) setFeedback(String(error));
    });
    return () => { current = false; };
  }, [view, focusMode]);

  useEffect(() => {
    if (mode === 'idle' || focusMode || !pointerAway) return;
    let current = true;
    let timer;
    async function checkPointer() {
      const inside = await invoke('pointer_over_notch').catch(() => panel.current?.matches(':hover'));
      if (!current) return;
      if (!inside) {
        dismissOutside();
      } else if (panel.current?.matches(':hover')) {
        setPointerAway(false);
      } else {
        // A native dropdown may extend past the panel. Keep watching until it closes.
        timer = setTimeout(checkPointer, POINTER_LEAVE_GRACE_MS);
      }
    }
    timer = setTimeout(checkPointer, POINTER_LEAVE_GRACE_MS);
    return () => {
      current = false;
      clearTimeout(timer);
    };
  }, [view, mode, focusMode, pointerAway]);

  useEffect(() => {
    if (mode !== 'idle' || busy || focusMode || now < quietUntil.current) return;
    const due = nextReminder(items, dismissed, now);
    if (due) {
      setActiveId(due.id);
      setView({ mode: 'reminder' });
    }
  }, [mode, items, dismissed, now, busy, focusMode]);

  function open(next, { animate = false, passive = false } = {}) {
    setFeedback('');
    setView({ mode: next, animate, passive });
  }

  function collapse() {
    if (busy) return;
    if (editing) {
      clearDraft();
      open('inbox');
      return;
    }
    if (mode === 'reminder' && active) {
      setDismissed((previous) => ({ ...previous, [active.id]: Date.now() + 60_000 }));
    }
    open('idle');
  }

  function clearDraft() {
    setText('');
    setSelection(null);
    setSuggested(null);
    setTime('15');
    setCustom('');
    setCategory(null);
  }

  function edit(item) {
    const previous = parkedEdit.current?.id === item.id ? parkedEdit.current : null;
    if (previous) parkedEdit.current = null;
    setText(previous?.text ?? item.text);
    setSelection(null);
    setSuggested(null);
    setTime(previous?.time ?? 'existing');
    setCustom(previous?.custom ?? localDateTime(item.dueAt));
    setCategory(previous?.category ?? item.category);
    setFeedback('');
    setView({ mode: 'capture', editing: item });
  }

  async function voiceInput() {
    const field = input.current;
    if (busy || voicePending || !field) return;
    setFeedback('');
    field.focus({ preventScroll: true });
    setVoicePending(true);
    try {
      await new Promise((resolve) => requestAnimationFrame(resolve));
      if (document.activeElement === field) await invoke('start_voice_typing');
    } catch (error) {
      setFeedback(String(error));
    } finally {
      setVoicePending(false);
    }
  }

  async function save(event) {
    event.preventDefault();
    if (busy) return;
    if (!text.trim()) {
      setFeedback('Enter a commitment first.');
      input.current?.focus();
      return;
    }
    const dueAt = time === 'existing' ? editing?.dueAt : reminderTime(time, custom);
    if (!dueAt) {
      setFeedback('Choose a valid time in the future.');
      return;
    }
    setBusy(true);
    setFeedback('');
    try {
      const command = editing ? 'edit_commitment' : 'save_commitment';
      setItems(await invoke(command, { id: editing?.id, text, dueAt, category: draftCategory }));
      if (editing && parkedEdit.current?.id === editing.id) parkedEdit.current = null;
      clearDraft();
      setView((current) => current === view ? { mode: editing ? 'inbox' : 'idle' } : current);
    } catch (error) {
      setFeedback(String(error));
    } finally {
      setBusy(false);
    }
  }

  async function resolve(item, snooze) {
    if (busy) return;
    setBusy(true);
    setFeedback('');
    try {
      const result = await invoke('resolve_commitment', { id: item.id, snooze });
      setItems(result.items);
      if (result.undoUntil) {
        setUndo({ id: item.id, until: result.undoUntil });
        if (mode === 'reminder') setView((current) => current === view ? { mode: 'inbox' } : current);
      } else if (mode === 'reminder') setView((current) => current === view ? { mode: 'idle' } : current);
    } catch (error) {
      setFeedback(String(error));
    } finally {
      setBusy(false);
    }
  }

  async function undoDone() {
    if (!undo || busy) return;
    setBusy(true);
    setFeedback('');
    try {
      setItems(await invoke('undo_completion', { id: undo.id }));
      setUndo(null);
    } catch (error) {
      setFeedback(String(error));
    } finally {
      setBusy(false);
    }
  }

  if (mode === 'idle') {
    return (
      <button
        type="button"
        className="pill"
        ref={pill}
        onPointerEnter={(event) => {
          if (event.pointerType === 'mouse' && event.buttons === 0) {
            open('inbox', { animate: true, passive: true });
          }
        }}
        onClick={() => open('inbox', { animate: true })}
        aria-label="Open Follow-up Inbox"
      />
    );
  }

  return (
    <main
      ref={panel}
      className={'panel ' + mode + (view.animate ? ' panel-opening' : '')}
      onPointerEnter={(event) => { if (event.pointerType === 'mouse') setPointerAway(false); }}
      onPointerLeave={(event) => { if (event.pointerType === 'mouse') setPointerAway(true); }}
      onKeyDown={(event) => { if (event.key === 'Escape') collapse(); }}
    >
      <header className="panel-header">
        <div className="heading">
          {/* <span className="heading-icon"><Icon name={{ inbox: 'inbox', capture: 'new', reminder: 'bell' }[mode]} /></span> */}
          <div>
            <h1 tabIndex={-1} ref={heading}>{{
              inbox: 'donna', capture: editing ? 'Edit commitment' : 'New commitment', reminder: 'Reminder',
            }[mode]}</h1>
            {mode === 'inbox' && <p className="heading-detail" aria-live="polite">{visibleItems.length} pending</p>}
            {mode === 'reminder' && <p className="heading-detail due">Due now</p>}
          </div>
        </div>
        <button className="collapse secondary" disabled={busy} aria-label="Collapse notch" onClick={collapse}>
          <Icon name="collapse" />
        </button>
      </header>

      {mode === 'inbox' && (
        <>
          <div className="inbox-toolbar">
            <div className="category-filters" role="group" aria-label="Filter commitments by category">
              {Object.entries({ all: 'All', ...categories }).map(([value, label]) => (
                <button key={value} type="button" className="filter-chip" aria-pressed={filter === value}
                  onClick={() => setFilter(value)}>{label}</button>
              ))}
            </div>
            <button type="button" className="inbox-add" disabled={busy || !!loadError}
              onClick={() => open('capture')} aria-label="New commitment" title="New commitment">
              <Icon name="new" />
            </button>
          </div>
          {loadError && <p className="error" role="alert">{loadError}</p>}
          <ul className="inbox-list" aria-label="Pending commitments">
            {visibleItems.map((item) => (
              <li key={item.id}>
                <button type="button" className="task-complete" disabled={busy} onClick={() => resolve(item, false)}
                  aria-label={'Mark ' + item.text + ' done'} title="Mark done"><Icon name="check" /></button>
                <div className="task-details">
                  <p className="commitment">{item.text}</p>
                  <div className="task-meta">
                    {filter === 'all' && <span className="task-category" data-category={item.category}>{categories[item.category]}</span>}
                    <time className={item.dueAt <= now ? 'due' : ''} dateTime={new Date(item.dueAt).toISOString()}>
                      {item.dueAt <= now ? 'Due now' : inboxDateFormat.format(item.dueAt)}
                    </time>
                  </div>
                </div>
                <div className="task-actions">
                  <button type="button" disabled={busy} onClick={() => edit(item)}
                    aria-label={'Edit ' + item.text} title="Edit"><Icon name="edit" /></button>
                  <button type="button" disabled={busy} onClick={() => resolve(item, true)}
                    aria-label={'Snooze ' + item.text + ' for 15 minutes'} title="Snooze 15 min"><Icon name="clock" /></button>
                </div>
              </li>
            ))}
          </ul>
          {!loadError && visibleItems.length === 0 && (
            <div className="empty"><Icon name="inbox" /><p>{filter === 'all' ? 'Your inbox is clear.' : 'No commitments in ' + categories[filter] + '.'}</p></div>
          )}
          {undo && undo.until > now && <div className="undo-row"><span role="status">Commitment completed</span><button type="button" className="secondary" disabled={busy} onClick={undoDone}>Undo</button></div>}
          {/* {shortcut && <footer className="inbox-footer"><span className="shortcut-hint">Capture selection <span><kbd>Ctrl</kbd> + <kbd>Shift</kbd></span></span></footer>} */}
        </>
      )}

      {mode === 'capture' && (
        <form className="capture-form" onSubmit={save}>
          <div className="capture-label">
            <label htmlFor="commitment">Commitment</label>
            <button type="button" className="secondary voice-input" onClick={voiceInput} disabled={busy || voicePending}
              aria-label="Dictate with Windows online Voice Typing" title="Windows online Voice Typing"><Icon name="mic" /></button>
          </div>
          <textarea id="commitment" maxLength={1000} ref={input} value={text} onChange={(event) => setText(event.target.value)}
            placeholder="What do you need to do?" />
          {selection && (
            <button className="use-selection secondary" type="button" disabled={busy} onClick={() => useSelection(selection)}>
              Use captured selection
            </button>
          )}
          <div className="capture-options">
            <label htmlFor="commitment-time">Remind me
              <select id="commitment-time" value={time} onChange={(event) => setTime(event.target.value)}>
                {editing && <option value="existing">Keep current time</option>}
                {reminderChoices.map(([value, label]) => <option key={value} value={value}>{label}</option>)}
              </select>
            </label>
            <label htmlFor="commitment-category">Category
              <select id="commitment-category" value={draftCategory} onChange={(event) => setCategory(event.target.value)}>
                {Object.entries(categories).map(([value, label]) => <option key={value} value={value}>{label}</option>)}
              </select>
            </label>
          </div>
          {time === 'custom' && (
            <input aria-label="Custom reminder date and time" type="datetime-local" value={custom}
              onChange={(event) => setCustom(event.target.value)} />
          )}
          {time === 'custom' && custom && custom === suggested && <small className="capture-help">Suggested: {dateFormat.format(new Date(suggested))}. Check the time before saving.</small>}
          {time === 'existing' && editing && <small className="capture-help">Current reminder: {dateFormat.format(editing.dueAt)}</small>}
          <div className="actions">
            <button type="submit" className="primary" disabled={busy || !!loadError}>{editing ? 'Save changes' : 'Save'}</button>
            <button type="button" className="secondary" disabled={busy} onClick={() => {
              if (editing) clearDraft();
              open('inbox');
            }}>Cancel</button>
          </div>
          {loadError && <p className="error" role="alert">{loadError}</p>}
        </form>
      )}

      {mode === 'reminder' && active && (
        <>
          <p className="reminder-text commitment" role="status">{active.text}</p>
          <div className="actions">
            <button className="primary" disabled={busy} onClick={() => resolve(active, false)}><Icon name="check" /> Done</button>
            <button className="secondary" disabled={busy} onClick={() => resolve(active, true)}><Icon name="clock" /> Snooze 15 min</button>
          </div>
        </>
      )}
      {feedback && <p className="error" role="alert">{feedback}</p>}
    </main>
  );
}

createRoot(document.getElementById('root')).render(<App />);
