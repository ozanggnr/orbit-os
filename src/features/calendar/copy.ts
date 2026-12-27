// Words the Calendar tab shows (UI-7b). Empty-state and error wording that the old Agenda tab used stays in
// `features/google/copy.ts` (AGENDA_COPY) so Settings and the island keep saying the same thing.
export const CALENDAR_COPY = {
  previousMonth: 'Previous month',
  nextMonth: 'Next month',
  today: 'Today',
  eventsLabel: 'Events',
  tasksLabel: 'Tasks due',
  taskDue: 'Due',
  taskDone: 'Done',
  localTasks: 'On this PC',
  zoneGuess: 'Time zone guessed',
  nothingPlanned: 'Nothing planned',
  nothingPlannedHint: 'Pick another day, or add an event in your calendar.',
  outsideWindow: 'Events are loaded for about 6 weeks back and 11 weeks ahead.',
  monthAnnouncement: (title: string): string => `Showing ${title}`,
} as const;
