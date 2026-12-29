import type { Banned, Hammer } from '../api.ts';

/** What one Hammer made of a ban: its answer, or why there is none. */
export type Outcome = { hammer: Hammer; answer?: Banned; error?: unknown };

/** Asks every Hammer by itself: one that fails does not keep the others from banning. */
export async function askEach(hammers: Hammer[], ask: (hammer: Hammer) => Promise<Banned>): Promise<Outcome[]> {
    const asked = hammers.map(async (hammer): Promise<Outcome> => {
        try {
            return { hammer, answer: await ask(hammer) };
        } catch (error) {
            return { hammer, error };
        }
    });
    return Promise.all(asked);
}

/** How many addresses are banned now, counted once for each Hammer. */
export function bannedIn(outcomes: Outcome[]): number {
    return outcomes.reduce((count, { answer }) => count + (answer?.banned.length ?? 0), 0);
}

/** Whether everything was banned everywhere, so that there is nothing to tell. */
export function isComplete(outcomes: Outcome[]): boolean {
    return outcomes.every(
        ({ answer }) => answer !== undefined && answer.refused.length === 0 && answer.kept.length === 0
    );
}

/** The addresses each Hammer did not ban because they are guarded. */
export function guardedIn(outcomes: Outcome[]): { hammer: Hammer; ips: string[] }[] {
    const guarded = outcomes.map(({ hammer, answer }) => ({
        hammer,
        ips: (answer?.refused ?? []).filter(({ code }) => code === 'guarded').map(({ ip }) => ip),
    }));
    return guarded.filter(({ ips }) => ips.length > 0);
}
