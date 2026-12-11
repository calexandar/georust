import { Link } from '@inertiajs/react';

import AppLayout from '../../components/AppLayout';
import { buttonSecondary, Card, EmptyState, PageHeader, SectionTitle } from '../../components/ui';
import { formatDate } from '../../format';
import type { AuditLog, Organization } from '../../types';

export default function Index({ organization, logs }: { organization: Organization; logs: AuditLog[] }) {
    return (
        <AppLayout title={`${organization.name} audit log`}>
            <PageHeader
                title="Audit log"
                description={`The 100 most recent sensitive actions in ${organization.name}.`}
                actions={
                    <Link href={`/organizations/${organization.id}`} className={buttonSecondary}>
                        Back to organization
                    </Link>
                }
            />

            <Card>
                <div className="border-b border-zinc-200 px-5 py-4 dark:border-zinc-800">
                    <SectionTitle>{logs.length} recorded actions</SectionTitle>
                </div>

                {logs.length === 0 ? (
                    <div className="p-5">
                        <EmptyState>No audit records yet.</EmptyState>
                    </div>
                ) : (
                    <ul className="divide-y divide-zinc-200 dark:divide-zinc-800">
                        {logs.map((log) => (
                            <li key={log.id} className="px-5 py-4">
                                <div className="flex flex-col gap-1 sm:flex-row sm:items-baseline sm:justify-between">
                                    <p className="font-mono text-sm font-medium text-zinc-900 dark:text-zinc-100">
                                        {log.action}
                                    </p>
                                    <p className="text-sm text-zinc-500 dark:text-zinc-400">
                                        {formatDate(log.created_at)}
                                    </p>
                                </div>

                                <p className="mt-1 text-sm text-zinc-500 dark:text-zinc-400">
                                    {log.actor?.name ?? 'System'} · {log.resource_type}
                                    {log.resource_id ? ` #${log.resource_id}` : ''}
                                </p>

                                {Object.keys(log.details).length > 0 && (
                                    <details className="mt-2">
                                        <summary className="cursor-pointer text-sm font-medium text-indigo-600 dark:text-indigo-400">
                                            Details
                                        </summary>
                                        <pre className="mt-2 overflow-x-auto rounded-lg bg-zinc-50 p-3 font-mono text-xs text-zinc-700 dark:bg-zinc-950 dark:text-zinc-300">
                                            {JSON.stringify(log.details, null, 2)}
                                        </pre>
                                    </details>
                                )}
                            </li>
                        ))}
                    </ul>
                )}
            </Card>
        </AppLayout>
    );
}
