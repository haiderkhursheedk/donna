const minute = 60_000;

export function reminderTime(option, custom, now = Date.now()) {
  if (option === 'custom') {
    const dueAt = new Date(custom).getTime();
    return Number.isFinite(dueAt) && dueAt > now ? dueAt : null;
  }
  if (option === 'tomorrow') {
    const date = new Date(now);
    date.setDate(date.getDate() + 1);
    date.setHours(9, 0, 0, 0);
    return date.getTime();
  }
  const delay = Number(option);
  return [1, 15, 60].includes(delay) ? now + delay * minute : null;
}

export function nextReminder(items, dismissed, now) {
  return items.find((item) => item.dueAt <= now && (dismissed[item.id] ?? 0) <= now);
}

export function localDateTime(timestamp) {
  const date = new Date(timestamp);
  const two = (value) => String(value).padStart(2, '0');
  return date.getFullYear() + '-' + two(date.getMonth() + 1) + '-' + two(date.getDate()) +
    'T' + two(date.getHours()) + ':' + two(date.getMinutes());
}

export function suggestCommitment(input, now = Date.now()) {
  const text = input.trim();
  const match = text.match(/^(.+?)\s+(today|tomorrow)\s+at\s+(\d{1,2})(?::([0-5]\d))?\s*([ap]m)?[.!]?$/is);
  if (!match) return null;
  const [, task, day, rawHour, rawMinutes, rawPeriod] = match;
  const period = rawPeriod?.toLowerCase();
  const hour = Number(rawHour);
  const minutes = Number(rawMinutes ?? '0');
  if (hour > 23 || (period && (hour < 1 || hour > 12))) return null;
  const date = new Date(now);
  date.setDate(date.getDate() + (day.toLowerCase() === 'tomorrow' ? 1 : 0));
  // An unqualified 1–11 is a tentative PM suggestion, shown for confirmation.
  const suggestedHour = period ? hour % 12 + (period === 'pm' ? 12 : 0) :
    hour > 0 && hour < 12 && !rawHour.startsWith('0') ? hour + 12 : hour;
  date.setHours(suggestedHour, minutes, 0, 0);
  const dueAt = date.getTime();
  if (dueAt <= now || date.getHours() !== suggestedHour || date.getMinutes() !== minutes) return null;
  return { text: task.trim(), dueAt };
}
