import { Link, router, useForm, usePage } from '@inertiajs/react';
import type { FormEvent } from 'react';

import AppLayout from '../../components/AppLayout';
import {
    buttonDanger,
    buttonPrimary,
    buttonSecondary,
    Card,
    EmptyState,
    FieldError,
    inputClass,
    labelClass,
    PageHeader,
    SectionTitle,
} from '../../components/ui';
import { formatDate, isExpired } from '../../format';
import type { ApiToken, Organization, SharedProps } from '../../types';

export default function Index({
    organization,
    tokens,
    can_manage,
    available_scopes,
}: {
    organization: Organization;
    tokens: ApiToken[];
    can_manage: boolean;
    available_scopes: string[];
}) {
    const { auth } = usePage<SharedProps>().props;
    const { flash } = usePage<SharedProps>();
    const plainTextToken = typeof flash.token === 'string' ? flash.token : null;

    return (
        <AppLayout title={`${organization.name} API tokens`}>
            <PageHeader
                title="API tokens"
                description={`Scoped credentials for the ${organization.name} management API.`}
                actions={
                    <Link href={`/organizations/${organization.id}`} className={buttonSecondary}>
                        Back to organization
                    </Link>
                }
            />

            {plainTextToken && (
                <Card className="mb-6 border-amber-300 bg-amber-50 dark:border-amber-700/60 dark:bg-amber-950/30">
                    <div className="p-5">
                        <h2 className="text-sm font-semibold text-amber-900 dark:text-amber-200">
                            Copy your new token now
                        </h2>
                        <p className="mt-1 text-sm text-amber-800 dark:text-amber-300">
                            This value is shown once and cannot be recovered. Store it somewhere safe.
                        </p>
                        <code className="mt-3 block overflow-x-auto rounded-lg bg-amber-100 px-3 py-2 font-mono text-sm text-amber-950 select-all dark:bg-amber-900/40 dark:text-amber-100">
                            {plainTextToken}
                        </code>
                    </div>
                </Card>
            )}

            <div className="grid gap-6 lg:grid-cols-3">
                <Card className="lg:col-span-2">
                    <div className="border-b border-zinc-200 px-5 py-4 dark:border-zinc-800">
                        <SectionTitle>Tokens</SectionTitle>
                    </div>

                    {tokens.length === 0 ? (
                        <div className="p-5">
                            <EmptyState>No API tokens have been created for this organization.</EmptyState>
                        </div>
                    ) : (
                        <ul className="divide-y divide-zinc-200 dark:divide-zinc-800">
                            {tokens.map((token) => (
                                <TokenRow
                                    key={token.id}
                                    organization={organization}
                                    token={token}
                                    isCurrentUser={token.user_id === auth.user?.id}
                                    canRevoke={can_manage || token.user_id === auth.user?.id}
                                />
                            ))}
                        </ul>
                    )}
                </Card>

                {can_manage ? (
                    <CreateTokenForm organization={organization} availableScopes={available_scopes} />
                ) : (
                    <Card className="h-fit p-5 text-sm text-zinc-500 dark:text-zinc-400">
                        Only organization administrators can create tokens. You can still revoke your own tokens.
                    </Card>
                )}
            </div>
        </AppLayout>
    );
}

function TokenRow({
    organization,
    token,
    isCurrentUser,
    canRevoke,
}: {
    organization: Organization;
    token: ApiToken;
    isCurrentUser: boolean;
    canRevoke: boolean;
}) {
    const revoked = token.revoked_at !== null;
    const expired = isExpired(token.expires_at);

    function revoke() {
        if (confirm(`Revoke “${token.name}”? Requests using it will stop working immediately.`)) {
            router.delete(`/organizations/${organization.id}/api-tokens/${token.id}`, { preserveScroll: true });
        }
    }

    return (
        <li className="px-5 py-4">
            <div className="flex flex-col gap-2 sm:flex-row sm:items-start sm:justify-between">
                <div className="min-w-0">
                    <div className="flex flex-wrap items-center gap-2">
                        <p className="text-sm font-medium text-zinc-900 dark:text-zinc-100">{token.name}</p>
                        {revoked ? (
                            <span className="rounded-full bg-red-50 px-2 py-0.5 text-xs font-medium text-red-700 dark:bg-red-500/10 dark:text-red-300">
                                Revoked
                            </span>
                        ) : expired ? (
                            <span className="rounded-full bg-amber-50 px-2 py-0.5 text-xs font-medium text-amber-700 dark:bg-amber-500/10 dark:text-amber-300">
                                Expired
                            </span>
                        ) : (
                            <span className="rounded-full bg-emerald-50 px-2 py-0.5 text-xs font-medium text-emerald-700 dark:bg-emerald-500/10 dark:text-emerald-300">
                                Active
                            </span>
                        )}
                    </div>

                    <p className="mt-1 text-sm text-zinc-500 dark:text-zinc-400">
                        {isCurrentUser ? 'Created by you' : `User #${token.user_id}`} · created{' '}
                        {formatDate(token.created_at)}
                    </p>
                    <p className="text-sm text-zinc-500 dark:text-zinc-400">
                        Expires {formatDate(token.expires_at)} · last used {formatDate(token.last_used_at)}
                    </p>

                    <div className="mt-2 flex flex-wrap gap-1">
                        {token.scopes.map((scope) => (
                            <span
                                key={scope}
                                className="rounded bg-zinc-100 px-2 py-0.5 font-mono text-xs text-zinc-600 dark:bg-zinc-800 dark:text-zinc-300"
                            >
                                {scope}
                            </span>
                        ))}
                    </div>
                </div>

                {canRevoke && !revoked && (
                    <button type="button" onClick={revoke} className={buttonDanger}>
                        Revoke
                    </button>
                )}
            </div>
        </li>
    );
}

function CreateTokenForm({ organization, availableScopes }: { organization: Organization; availableScopes: string[] }) {
    const { data, setData, post, processing, errors, reset, transform } = useForm({
        name: '',
        scopes: ['organizations:read'],
        expires_in_days: '',
    });

    function toggleScope(scope: string, checked: boolean) {
        setData('scopes', checked ? [...data.scopes, scope] : data.scopes.filter((value) => value !== scope));
    }

    function submit(event: FormEvent<HTMLFormElement>) {
        event.preventDefault();

        transform((form) => ({
            ...form,
            expires_in_days: form.expires_in_days === '' ? null : Number(form.expires_in_days),
        }));

        post(`/organizations/${organization.id}/api-tokens`, {
            preserveScroll: true,
            onSuccess: () => reset(),
        });
    }

    return (
        <Card className="h-fit">
            <div className="border-b border-zinc-200 px-5 py-4 dark:border-zinc-800">
                <SectionTitle>Create token</SectionTitle>
            </div>

            <form onSubmit={submit} className="space-y-4 p-5">
                <div>
                    <label htmlFor="token-name" className={labelClass}>
                        Name
                    </label>
                    <input
                        id="token-name"
                        type="text"
                        required
                        value={data.name}
                        onChange={(event) => setData('name', event.target.value)}
                        className={`mt-1.5 ${inputClass}`}
                        placeholder="CI pipeline"
                    />
                    <FieldError message={errors.name} />
                </div>

                <fieldset>
                    <legend className={labelClass}>Scopes</legend>
                    <div className="mt-2 space-y-2">
                        {availableScopes.map((scope) => (
                            <label
                                key={scope}
                                className="flex items-center gap-2 text-sm text-zinc-600 dark:text-zinc-400"
                            >
                                <input
                                    type="checkbox"
                                    checked={data.scopes.includes(scope)}
                                    onChange={(event) => toggleScope(scope, event.target.checked)}
                                    className="h-4 w-4 rounded border-zinc-300 text-indigo-600 focus:ring-indigo-500"
                                />
                                <span className="font-mono text-xs">{scope}</span>
                            </label>
                        ))}
                    </div>
                    <FieldError message={errors.scopes} />
                </fieldset>

                <div>
                    <label htmlFor="token-expiry" className={labelClass}>
                        Expires in days <span className="font-normal text-zinc-400">(optional)</span>
                    </label>
                    <input
                        id="token-expiry"
                        type="number"
                        min={1}
                        max={365}
                        value={data.expires_in_days}
                        onChange={(event) => setData('expires_in_days', event.target.value)}
                        className={`mt-1.5 ${inputClass}`}
                        placeholder="90"
                    />
                    <FieldError message={errors.expires_in_days} />
                </div>

                <button type="submit" disabled={processing} className={`w-full ${buttonPrimary}`}>
                    {processing ? 'Creating…' : 'Create token'}
                </button>

                <p className="text-xs text-zinc-500 dark:text-zinc-400">
                    Use the token as <code className="font-mono">Authorization: Bearer &lt;token&gt;</code> against{' '}
                    <code className="font-mono">/api/v1</code>.
                </p>
            </form>
        </Card>
    );
}
