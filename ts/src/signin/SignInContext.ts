import { createContext, useContext } from 'react';
import type { Hammer } from '../api.ts';
import type { SignIn } from './signIn.ts';

type Person = {
    signIn: SignIn;
    /** The Hammers of the tenants, in the order of the configuration. */
    hammers: Hammer[];
};

export const SignInContext = createContext<Person | undefined>(undefined);

export function usePerson(): Person {
    const person = useContext(SignInContext);
    if (person === undefined) {
        throw new Error('Nobody is signed in here.');
    }
    return person;
}
