const number = new Intl.NumberFormat("en-IN");
const rupees = new Intl.NumberFormat("en-IN", { style: "currency", currency: "INR", maximumFractionDigits: 2 });
const day = new Intl.DateTimeFormat("en-IN", { day: "numeric", month: "short", timeZone: "Asia/Kolkata" });
const dateTime = new Intl.DateTimeFormat("en-IN", {
  day: "numeric", month: "short", year: "numeric", hour: "numeric", minute: "2-digit", timeZone: "Asia/Kolkata",
});

export const count = (value: number) => number.format(value);
export const money = (paise: number) => rupees.format(paise / 100);
export const shortDate = (value: string) => day.format(new Date(`${value}T00:00:00+05:30`));
export const istTime = (value: string) => dateTime.format(new Date(value));

export function istDate(daysAgo = 0) {
  return new Date(Date.now() + 330 * 60_000 - daysAgo * 86_400_000).toISOString().slice(0, 10);
}

export function duration(seconds: number) {
  if (seconds < 60) return `${count(seconds)}s`;
  const minutes = Math.floor(seconds / 60);
  if (minutes < 60) return `${count(minutes)}m ${seconds % 60}s`;
  return `${count(Math.floor(minutes / 60))}h ${minutes % 60}m`;
}
