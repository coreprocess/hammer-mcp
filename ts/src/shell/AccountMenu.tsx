import {
    Avatar,
    Button,
    Menu,
    MenuDivider,
    MenuGroup,
    MenuGroupHeader,
    MenuItem,
    MenuItemRadio,
    MenuList,
    MenuPopover,
    MenuTrigger,
} from '@fluentui/react-components';
import { LocalLanguageRegular, SignOutRegular } from '@fluentui/react-icons';
import { type Appearance, readAppearance } from '../appearance.ts';
import { useWords } from '../language/LanguageContext.tsx';
import { usePerson } from '../signin/SignInContext.ts';
import { chooseAppearance, useAppearance } from '../theme.ts';

const APPEARANCE = 'appearance';
const APPEARANCES: Appearance[] = ['system', 'light', 'dark'];

/** Who is signed in, and what they can choose for themselves: the language, and light or dark. */
export function AccountMenu() {
    const { signIn } = usePerson();
    const { texts, language, choose } = useWords();
    const appearance = useAppearance();
    const other = language === 'de' ? 'en' : 'de';
    return (
        <Menu
            checkedValues={{ [APPEARANCE]: [appearance] }}
            onCheckedValueChange={(_, { checkedItems }) => chooseAppearance(readAppearance(checkedItems[0]))}
        >
            <MenuTrigger disableButtonEnhancement>
                <Button
                    appearance="transparent"
                    shape="circular"
                    aria-label={texts.shell.account(signIn.name)}
                    icon={<Avatar name={signIn.name} color="brand" aria-hidden />}
                />
            </MenuTrigger>
            <MenuPopover>
                <MenuList>
                    <MenuGroup>
                        <MenuGroupHeader>{signIn.name}</MenuGroupHeader>
                        <MenuItem icon={<LocalLanguageRegular />} lang={other} onClick={() => choose(other)}>
                            {texts.otherLanguage}
                        </MenuItem>
                        {!signIn.isOpen && (
                            <MenuItem icon={<SignOutRegular />} onClick={() => signIn.signOut()}>
                                {texts.shell.signOut}
                            </MenuItem>
                        )}
                    </MenuGroup>
                    <MenuDivider />
                    <MenuGroup>
                        <MenuGroupHeader>{texts.shell.appearance}</MenuGroupHeader>
                        {APPEARANCES.map((value) => (
                            <MenuItemRadio key={value} name={APPEARANCE} value={value}>
                                {texts.shell.appearances[value]}
                            </MenuItemRadio>
                        ))}
                    </MenuGroup>
                </MenuList>
            </MenuPopover>
        </Menu>
    );
}
