import type { Hammer } from './api.ts';

/** What one Hammer made of a call: its answer, or why there is none. */
export type Asked<Answer> = { hammer: Hammer; answer?: Answer; error?: unknown };

/** Asks every Hammer by itself: one that fails does not keep the others from answering. */
export async function askEach<Answer>(
    hammers: Hammer[],
    ask: (hammer: Hammer) => Promise<Answer>
): Promise<Asked<Answer>[]> {
    const asked = hammers.map(async (hammer): Promise<Asked<Answer>> => {
        try {
            return { hammer, answer: await ask(hammer) };
        } catch (error) {
            return { hammer, error };
        }
    });
    return Promise.all(asked);
}
