import { Button, makeStyles, Text } from '@fluentui/react-components';
import { ChevronLeftRegular, ChevronRightRegular } from '@fluentui/react-icons';
import { useWords } from '../language/LanguageContext.tsx';

const useStyles = makeStyles({
    pager: { display: 'flex', alignItems: 'center', gap: '8px', marginLeft: 'auto' },
});

type Props = { page: number; pages: number; onPage: (page: number) => void };

/** Leads through the pages of a list. Shows nothing when there is one page only. */
export function Pager({ page, pages, onPage }: Props) {
    const styles = useStyles();
    const { texts, formats } = useWords();
    if (pages <= 1) {
        return null;
    }
    return (
        <div className={styles.pager}>
            <Button
                appearance="subtle"
                icon={<ChevronLeftRegular />}
                aria-label={texts.common.previous}
                disabled={page === 1}
                onClick={() => onPage(page - 1)}
            />
            <Text>{texts.common.page(formats.number(page), formats.number(pages))}</Text>
            <Button
                appearance="subtle"
                icon={<ChevronRightRegular />}
                aria-label={texts.common.next}
                disabled={page === pages}
                onClick={() => onPage(page + 1)}
            />
        </div>
    );
}
