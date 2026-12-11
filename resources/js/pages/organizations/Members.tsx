import { Link, router, useForm, usePage } from '@inertiajs/react';
import type { FormEvent } from 'react';

import AppLayout from '../../components/AppLayout';
import {
    buttonPrimary,
    buttonSecondary,
    Card,
    FieldError,
    inputClass,
    labelClass,
    PageHeader,
    RoleBadge,
} from '../../components/ui';
import { formatDate } from '../../format';
import type { Organization, OrganizationMember, Role, SharedProps } from '../../types';
import { ROLES } from '../../types';

export default function Members({
    organization,
    memberships,
}: {
    organization: Organization;
    memberships: OrganizationMember[];
}) {
    const currentUser = usePage<SharedProps>().props.auth.user;

    return (
        <AppLayout title={`${organization.name} members`}>
            <PageHeader
                title="Members"
                description={`People with access to ${organization.name}.`}
                actions={
                    <Link href={`/organizations/${organization.id}`} className={buttonSecondary}>
                        Back to organization
                    </Link>
                }
            />

            <div className="grid gap-6 lg:grid-cols-3">
                <Card className="lg:col-span-2">
                    <div className="border-b border-zinc-200 px-5 py-4 dark:border-zinc-800">
                        <h2 className="text-sm font-semibold text-zinc-900 dark:text-zinc-100">
                            {memberships.length} {memberships.length === 1 ? 'member' : 'members'}
                        </h2>
                    </div>

                    <ul className="divide-y divide-zinc-200 dark:divide-zinc-800">
                        {memberships.map((membership) => (
                            <MemberRow
                                key={membership.id}
                                organization={organization}
                                membership={membership}
                                isCurrentUser={membership.user_id === currentUser?.id}
                            />
                        ))}
                    </ul>
                </Card>

                <InviteForm organization={organization} />
            </div>
        </AppLayout>
    );
}

function MemberRow({
    organization,
    membership,
    isCurrentUser,
}: {
    organization: Organization;
    membership: OrganizationMember;
    isCurrentUser: boolean;
}) {
    const { data, setData, patch, processing } = useForm({ role: membership.role });

    function updateRole(event: FormEvent<HTMLFormElement>) {
        event.preventDefault();
        patch(`/organizations/${organization.id}/members/${membership.id}`, { preserveScroll: true });
    }

    function removeMember() {
        const name = membership.user?.name ?? 'this member';

        if (confirm(`Remove ${name} from ${organization.name}?`)) {
            router.delete(`/organizations/${organization.id}/members/${membership.id}`, { preserveScroll: true });
        }
    }

    return (
        <li className="flex flex-col gap-3 px-5 py-4 sm:flex-row sm:items-center sm:justify-between">
            <div className="min-w-0">
                <p className="truncate text-sm font-medium text-zinc-900 dark:text-zinc-100">
                    {membership.user?.name ?? `User #${membership.user_id}`}
                    {isCurrentUser && <span className="ml-2 text-xs font-normal text-zinc-500">(you)</span>}
                </p>
                <p className="truncate text-sm text-zinc-500 dark:text-zinc-400">
                    {membership.user?.email ?? 'Unknown email'} · joined {formatDate(membership.created_at)}
                </p>
            </div>

            <div className="flex items-center gap-2">
                <RoleBadge role={membership.role} />

                <form onSubmit={updateRole} className="flex items-center gap-2">
                    <select
                        aria-label={`Role for ${membership.user?.name ?? 'member'}`}
                        value={data.role}
                        onChange={(event) => setData('role', event.target.value as Role)}
                        className="rounded-lg border border-zinc-300 bg-white px-2 py-1 text-sm dark:border-zinc-700 dark:bg-zinc-950"
                    >
                        {ROLES.map((role) => (
                            <option key={role} value={role} className="capitalize">
                                {role}
                            </option>
                        ))}
                    </select>

                    <button
                        type="submit"
                        disabled={processing || data.role === membership.role}
                        className="text-sm font-medium text-indigo-600 hover:text-indigo-500 disabled:opacity-40 dark:text-indigo-400"
                    >
                        Save
                    </button>
                </form>

                <button
                    type="button"
                    onClick={removeMember}
                    className="text-sm font-medium text-red-600 hover:text-red-500 dark:text-red-400"
                >
                    Remove
                </button>
            </div>
        </li>
    );
}

function InviteForm({ organization }: { organization: Organization }) {
    const { data, setData, post, processing, errors, reset } = useForm({
        email: '',
        role: 'member' as Role,
    });

    function submit(event: FormEvent<HTMLFormElement>) {
        event.preventDefault();

        post(`/organizations/${organization.id}/members`, {
            preserveScroll: true,
            onSuccess: () => reset(),
        });
    }

    return (
        <Card className="h-fit">
            <div className="border-b border-zinc-200 px-5 py-4 dark:border-zinc-800">
                <h2 className="text-sm font-semibold text-zinc-900 dark:text-zinc-100">Add a member</h2>
                <p className="mt-1 text-sm text-zinc-500 dark:text-zinc-400">
                    The person must already have a GeoRust account.
                </p>
            </div>

            <form onSubmit={submit} className="space-y-4 p-5">
                <div>
                    <label htmlFor="member-email" className={labelClass}>
                        Email
                    </label>
                    <input
                        id="member-email"
                        type="email"
                        required
                        value={data.email}
                        onChange={(event) => setData('email', event.target.value)}
                        className={`mt-1.5 ${inputClass}`}
                        placeholder="teammate@example.com"
                    />
                    <FieldError message={errors.email} />
                </div>

                <div>
                    <label htmlFor="member-role" className={labelClass}>
                        Role
                    </label>
                    <select
                        id="member-role"
                        value={data.role}
                        onChange={(event) => setData('role', event.target.value as Role)}
                        className={`mt-1.5 ${inputClass}`}
                    >
                        {ROLES.map((role) => (
                            <option key={role} value={role} className="capitalize">
                                {role}
                            </option>
                        ))}
                    </select>
                    <FieldError message={errors.role} />
                </div>

                <button type="submit" disabled={processing} className={`w-full ${buttonPrimary}`}>
                    {processing ? 'Adding…' : 'Add member'}
                </button>
            </form>
        </Card>
    );
}
