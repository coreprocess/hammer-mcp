// Times and numbers in the words of a language.

const HOUR_S = 60 * 60;
const DAY_S = 24 * HOUR_S;
const DAY_MS = DAY_S * 1000;
export type Formats = ReturnType<typeof createFormats>;

function startOfDay(time: number): number {
    return new Date(time).setHours(0, 0, 0, 0);
}

/** How many midnights lie between now and then. */
export function daysUntil(time: string, now = Date.now()): number {
    // rounded, because two days a year have another length
    return Math.round((startOfDay(new Date(time).getTime()) - startOfDay(now)) / DAY_MS);
}

export function createFormats(locale: string) {
    const clock = new Intl.DateTimeFormat(locale, { timeStyle: 'short' });
    const day = new Intl.DateTimeFormat(locale, { dateStyle: 'long' });
    const dayOfYear = new Intl.DateTimeFormat(locale, { day: 'numeric', month: 'long' });
    const relative = new Intl.RelativeTimeFormat(locale, { numeric: 'auto' });
    const names = new Intl.ListFormat(locale);
    const number = new Intl.NumberFormat(locale);
    const amount = (unit: string, count: number) =>
        new Intl.NumberFormat(locale, { style: 'unit', unit, unitDisplay: 'long' }).format(count);

    return {
        /** "today, 09:12", "21 December, 07:00", and with the year when it is another one. */
        moment(time: string, now = Date.now()): string {
            const date = new Date(time);
            const days = daysUntil(time, now);
            const isThisYear = date.getFullYear() === new Date(now).getFullYear();
            const name =
                Math.abs(days) <= 1 ? relative.format(days, 'day') : (isThisYear ? dayOfYear : day).format(date);
            return `${name}, ${clock.format(date)}`;
        },
        /** "24 hours", "7 days" */
        duration(seconds: number): string {
            if (seconds > DAY_S && seconds % DAY_S === 0) {
                return amount('day', seconds / DAY_S);
            }
            return seconds % HOUR_S === 0
                ? amount('hour', seconds / HOUR_S)
                : amount('minute', Math.ceil(seconds / 60));
        },
        number: (count: number) => number.format(count),
        names: (all: string[]) => names.format(all),
    };
}

/** For the beginning of a cell or a sentence. */
export function capitalised(text: string): string {
    return text.charAt(0).toLocaleUpperCase() + text.slice(1);
}
