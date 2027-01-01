import { Button, makeStyles, mergeClasses, Subtitle1, tokens } from '@fluentui/react-components';
import { ShieldProhibitedRegular } from '@fluentui/react-icons';
import { useState } from 'react';
import { Link, NavLink, Outlet } from 'react-router';
import { BanDialog } from '../bans/BanDialog.tsx';
import { useWords } from '../language/LanguageContext.tsx';
import { usePerson } from '../signin/SignInContext.ts';
import { AccountMenu } from './AccountMenu.tsx';
import { Logo } from './Logo.tsx';

const NARROW = '@media (max-width: 640px)';

const useStyles = makeStyles({
    shell: { minHeight: '100vh', backgroundColor: tokens.colorNeutralBackground2 },
    notice: {
        padding: '4px 16px',
        textAlign: 'center',
        fontSize: tokens.fontSizeBase200,
        backgroundColor: tokens.colorPaletteYellowBackground2,
    },
    header: {
        display: 'flex',
        flexWrap: 'wrap',
        alignItems: 'center',
        columnGap: '32px',
        padding: '0 clamp(16px, 3vw, 40px)',
        backgroundColor: tokens.colorNeutralBackground1,
        borderBottom: `1px solid ${tokens.colorNeutralStroke2}`,
    },
    brand: {
        display: 'inline-flex',
        alignItems: 'center',
        gap: '10px',
        minHeight: '56px',
        color: tokens.colorNeutralForeground1,
        textDecorationLine: 'none',
        ':focus-visible': { outline: `2px solid ${tokens.colorStrokeFocus2}` },
    },
    areas: { flex: '1 1 auto', [NARROW]: { order: 1, flexBasis: '100%' } },
    links: { display: 'flex', gap: '24px', margin: 0, padding: 0, listStyleType: 'none' },
    link: {
        display: 'inline-flex',
        alignItems: 'center',
        minHeight: '56px',
        boxSizing: 'border-box',
        padding: '0 4px',
        borderTop: '3px solid transparent',
        borderBottom: '3px solid transparent',
        color: tokens.colorNeutralForeground2,
        textDecorationLine: 'none',
        whiteSpace: 'nowrap',
        ':hover': { color: tokens.colorNeutralForeground1 },
        ':focus-visible': { outline: `2px solid ${tokens.colorStrokeFocus2}`, outlineOffset: '-2px' },
        [NARROW]: { minHeight: '48px' },
    },
    active: {
        color: tokens.colorNeutralForeground1,
        fontWeight: tokens.fontWeightSemibold,
        borderBottomColor: tokens.colorBrandForeground1,
    },
    actions: { display: 'flex', alignItems: 'center', gap: '12px', [NARROW]: { marginLeft: 'auto' } },
});

/** The header around the page of the address. */
export function Shell() {
    const styles = useStyles();
    const { texts } = useWords();
    const { signIn } = usePerson();
    const [isBanning, setIsBanning] = useState(false);
    const areas = [
        { to: '/', label: texts.shell.bans },
        { to: '/shutdown', label: texts.shell.shutdown },
        { to: '/alerts', label: texts.shell.alerts },
    ];
    return (
        <div className={styles.shell}>
            {signIn.isOpen && <aside className={styles.notice}>{texts.signIn.development}</aside>}
            <header className={styles.header}>
                <Link to="/" className={styles.brand}>
                    <Logo />
                    <Subtitle1>Hammer</Subtitle1>
                </Link>
                <nav aria-label={texts.shell.areas} className={styles.areas}>
                    <ul className={styles.links}>
                        {areas.map(({ to, label }) => (
                            <li key={to}>
                                <NavLink
                                    to={to}
                                    end={to === '/'}
                                    className={({ isActive }) => mergeClasses(styles.link, isActive && styles.active)}
                                >
                                    {label}
                                </NavLink>
                            </li>
                        ))}
                    </ul>
                </nav>
                <div className={styles.actions}>
                    <Button appearance="primary" icon={<ShieldProhibitedRegular />} onClick={() => setIsBanning(true)}>
                        {texts.shell.ban}
                    </Button>
                    <AccountMenu />
                </div>
            </header>
            <Outlet />
            {isBanning && <BanDialog onClose={() => setIsBanning(false)} />}
        </div>
    );
}
