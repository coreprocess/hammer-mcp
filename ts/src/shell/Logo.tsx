import { tokens } from '@fluentui/react-components';

export function Logo() {
    return (
        <svg aria-hidden="true" width="28" height="28" viewBox="0 0 28 28">
            <g fill={tokens.colorBrandForeground1} transform="rotate(-45 14 14)">
                <rect x="5" y="4" width="18" height="9" rx="2" />
                <rect x="12" y="14" width="4" height="12" rx="1.5" />
            </g>
        </svg>
    );
}
