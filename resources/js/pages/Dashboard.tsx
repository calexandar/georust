import { Link } from '@inertiajs/react';

import AppLayout from '../components/AppLayout';
import { buttonSecondary, Card, EmptyState, PageHeader, RoleBadge } from '../components/ui';
import { formatDate } from '../format';
import type { OrganizationMember } from '../types';

export default function Dashboard({ memberships }: { memberships: OrganizationMember[] }) {
    const organizations = memberships.filter((membership) => membership.organization);
    const managed = organizations.filter((membership) => membership.role !== 'member').length;

    return (
        <AppLayout title="Dashboard">
            <PageHeader
                title="Dashboard"
                description="Your organizations and workspaces live here."
                actions={
                    <Link href="/organizations" className={buttonSecondary}>
                        Manage organizations
                    </Link>
                }
            />

            <div className="mb-6 grid gap-4 sm:grid-cols-3">
                <Card className="p-5">
                    <p className="text-sm text-zinc-500 dark:text-zinc-400">Organizations</p>
                    <p className="mt-2 text-3xl font-semibold">{organizations.length}</p>
                </Card>
                <Card className="p-5">
                    <p className="text-sm text-zinc-500 dark:text-zinc-400">Administrated</p>
                    <p className="mt-2 text-3xl font-semibold">{managed}</p>
                </Card>
                <Card className="p-5">
                    <p className="text-sm text-zinc-500 dark:text-zinc-400">Member since</p>
                    <p className="mt-2 text-lg font-medium">
                        {organizations.at(0) ? formatDate(organizations.at(0)?.created_at) : '—'}
                    </p>
                </Card>
            </div>

            <Card>
                <div className="flex items-center justify-between border-b border-zinc-200 px-5 py-4 dark:border-zinc-800">
                    <h2 className="text-sm font-semibold text-zinc-900 dark:text-zinc-100">Your organizations</h2>
                    <Link
                        href="/organizations"
                        className="text-sm font-medium text-indigo-600 hover:text-indigo-500 dark:text-indigo-400"
                    >
                        View all
                    </Link>
                </div>

                {organizations.length === 0 ? (
                    <div className="p-5">
                        <EmptyState>
                            You are not a member of any organization yet.{' '}
                            <Link href="/organizations" className="font-medium text-indigo-600 dark:text-indigo-400">
                                Create one
                            </Link>
                            .
                        </EmptyState>
                    </div>
                ) : (
                    <ul className="divide-y divide-zinc-200 dark:divide-zinc-800">
                        {organizations.map((membership) => (
                            <li key={membership.id} className="flex items-center justify-between gap-4 px-5 py-4">
                                <div>
                                    <Link
                                        href={`/organizations/${membership.organization_id}`}
                                        className="font-medium text-zinc-900 hover:text-indigo-600 dark:text-zinc-100 dark:hover:text-indigo-400"
                                    >
                                        {membership.organization?.name}
                                    </Link>
                                    <p className="text-sm text-zinc-500 dark:text-zinc-400">
                                        {membership.organization?.slug}
                                    </p>
                                </div>

                                <div className="flex items-center gap-3">
                                    <RoleBadge role={membership.role} />
                                    <Link
                                        href={`/organizations/${membership.organization_id}`}
                                        className="hidden text-sm font-medium text-zinc-500 hover:text-zinc-900 sm:block dark:text-zinc-400 dark:hover:text-zinc-100"
                                    >
                                        Open
                                    </Link>
                                </div>
                            </li>
                        ))}
                    </ul>
                )}
            </Card>
        </AppLayout>
    );
}
