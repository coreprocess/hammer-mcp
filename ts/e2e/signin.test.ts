import { expect, test } from '@playwright/test';

// the development server allows no connection to a sign-in, since nobody signs in there
test.use({ bypassCSP: true });

test('the browser goes to the sign-in page and asks for every Hammer', async ({ page }) => {
    const tenant = '00000000-0000-0000-0000-000000000001';
    const client = '00000000-0000-0000-0000-0000000000aa';
    const authority = 'https://login.microsoftonline.com';
    const hammers = [
        { name: 'north', label: 'Tenant North', scope: 'api://00000000-0000-0000-0000-0000000000b1/access' },
        { name: 'south', label: 'Tenant South', scope: 'api://00000000-0000-0000-0000-0000000000b2/access' },
    ];
    const config = { version: 'dev', sign_in: { authority, tenant_id: tenant, client_id: client }, hammers };
    await page.route('/config.json', (route) => route.fulfill({ json: config }));
    const base = `${authority}/${tenant}`;
    // nothing of this test reaches Microsoft
    await page.route(`${authority}/**`, (route) => {
        const address = route.request().url();
        if (address.includes('openid-configuration')) {
            const metadata = {
                issuer: `${base}/v2.0`,
                authorization_endpoint: `${base}/oauth2/v2.0/authorize`,
                token_endpoint: `${base}/oauth2/v2.0/token`,
                end_session_endpoint: `${base}/oauth2/v2.0/logout`,
            };
            return route.fulfill({ json: metadata, headers: { 'Access-Control-Allow-Origin': '*' } });
        }
        return route.fulfill({ body: 'Sign in' });
    });
    await page.goto('/');
    await page.waitForURL(/oauth2\/v2\.0\/authorize/);
    const asked = new URL(page.url()).searchParams;
    expect(asked.get('client_id')).toBe(client);
    // one sign-in, and the agreement to every Hammer with it
    for (const { scope } of hammers) {
        expect(asked.get('scope')).toContain(scope);
    }
    expect(asked.get('code_challenge_method')).toBe('S256');
});
