import { Link, router, useForm } from '@inertiajs/react';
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
    RoleBadge,
    SectionTitle,
} from '../../components/ui';
import { formatDate } from '../../format';
import type { Organization, OrganizationMember, Workspace } from '../../types';

export default function Show({
    organization,
    memberships,
    workspaces,
    can_manage,
    can_delete,
}: {
    organization: Organization;
    memberships: OrganizationMember[];
    workspaces: Workspace[];
    can_manage: boolean;
    can_delete: boolean;
}) {
    const settings = useForm({
        name: organization.name,
        slug: organization.slug,
    });

    const workspaceForm = useForm({
        name: '',
        slug: '',
        description: '',
    });

    function updateOrganization(event: FormEvent<HTMLFormElement>) {
        event.preventDefault();
        settings.patch(`/organizations/${organization.id}`);
    }

    function createWorkspace(event: FormEvent<HTMLFormElement>) {
        event.preventDefault();

        workspaceForm.transform((form) => ({
            ...form,
            slug: form.slug.trim() === '' ? null : form.slug.trim(),
            description: form.description.trim() === '' ? null : form.description.trim(),
        }));

        workspaceForm.post(`/organizations/${organization.id}/workspaces`, {
            onSuccess: () => workspaceForm.reset(),
        });
    }

    function destroyOrganization() {
        if (confirm(`Delete “${organization.name}” and everything inside it? This cannot be undone.`)) {
            router.delete(`/organizations/${organization.id}`);
        }
    }

    return (
        <AppLayout title={organization.name}>
            <PageHeader
                title={organization.name}
                description={`${organization.slug} · created ${formatDate(organization.created_at)}`}
                actions={
                    <>
                        <Link href={`/organizations/${organization.id}/members`} className={buttonSecondary}>
                            Members
                        </Link>
                        <Link href={`/organizations/${organization.id}/datastores`} className={buttonSecondary}>
                            Datastores
                        </Link>
                        <Link href={`/organizations/${organization.id}/layers`} className={buttonSecondary}>
                            Layers
                        </Link>
                        <Link href={`/organizations/${organization.id}/styles`} className={buttonSecondary}>
                            Styles
                        </Link>
                        <Link href={`/organizations/${organization.id}/api-tokens`} className={buttonSecondary}>
                            API tokens
                        </Link>
                        <Link href={`/organizations/${organization.id}/audit-logs`} className={buttonSecondary}>
                            Audit log
                        </Link>
                        {can_delete && (
                            <button type="button" onClick={destroyOrganization} className={buttonDanger}>
                                Delete
                            </button>
                        )}
                    </>
                }
            />

            <div className="grid gap-6 lg:grid-cols-3">
                <div className="space-y-6 lg:col-span-2">
                    <Card>
                        <div className="flex items-center justify-between border-b border-zinc-200 px-5 py-4 dark:border-zinc-800">
                            <SectionTitle>Workspaces</SectionTitle>
                            <span className="text-sm text-zinc-500 dark:text-zinc-400">{workspaces.length}</span>
                        </div>

                        {workspaces.length === 0 ? (
                            <div className="p-5">
                                <EmptyState>
                                    No workspaces yet.
                                    {can_manage ? ' Create one using the form.' : ' An administrator can create one.'}
                                </EmptyState>
                            </div>
                        ) : (
                            <ul className="divide-y divide-zinc-200 dark:divide-zinc-800">
                                {workspaces.map((workspace) => (
                                    <li key={workspace.id} className="px-5 py-4">
                                        <Link
                                            href={`/organizations/${organization.id}/workspaces/${workspace.id}`}
                                            className="font-medium text-zinc-900 hover:text-indigo-600 dark:text-zinc-100 dark:hover:text-indigo-400"
                                        >
                                            {workspace.name}
                                        </Link>
                                        <p className="text-sm text-zinc-500 dark:text-zinc-400">
                                            {workspace.description ?? workspace.slug}
                                        </p>
                                    </li>
                                ))}
                            </ul>
                        )}
                    </Card>

                    <Card>
                        <div className="flex items-center justify-between border-b border-zinc-200 px-5 py-4 dark:border-zinc-800">
                            <SectionTitle>Members</SectionTitle>
                            <Link
                                href={`/organizations/${organization.id}/members`}
                                className="text-sm font-medium text-indigo-600 hover:text-indigo-500 dark:text-indigo-400"
                            >
                                Manage
                            </Link>
                        </div>

                        <ul className="divide-y divide-zinc-200 dark:divide-zinc-800">
                            {memberships.slice(0, 5).map((membership) => (
                                <li key={membership.id} className="flex items-center justify-between gap-4 px-5 py-3">
                                    <div>
                                        <p className="text-sm font-medium text-zinc-900 dark:text-zinc-100">
                                            {membership.user?.name ?? `User #${membership.user_id}`}
                                        </p>
                                        <p className="text-sm text-zinc-500 dark:text-zinc-400">
                                            {membership.user?.email}
                                        </p>
                                    </div>
                                    <RoleBadge role={membership.role} />
                                </li>
                            ))}
                        </ul>
                    </Card>
                </div>

                <div className="space-y-6">
                    {can_manage && (
                        <Card>
                            <div className="border-b border-zinc-200 px-5 py-4 dark:border-zinc-800">
                                <SectionTitle>Organization settings</SectionTitle>
                            </div>

                            <form onSubmit={updateOrganization} className="space-y-4 p-5">
                                <div>
                                    <label htmlFor="org-name" className={labelClass}>
                                        Name
                                    </label>
                                    <input
                                        id="org-name"
                                        type="text"
                                        required
                                        value={settings.data.name}
                                        onChange={(event) => settings.setData('name', event.target.value)}
                                        className={`mt-1.5 ${inputClass}`}
                                    />
                                    <FieldError message={settings.errors.name} />
                                </div>

                                <div>
                                    <label htmlFor="org-slug" className={labelClass}>
                                        Slug
                                    </label>
                                    <input
                                        id="org-slug"
                                        type="text"
                                        required
                                        value={settings.data.slug}
                                        onChange={(event) => settings.setData('slug', event.target.value)}
                                        className={`mt-1.5 ${inputClass}`}
                                    />
                                    <FieldError message={settings.errors.slug} />
                                </div>

                                <button type="submit" disabled={settings.processing} className={buttonPrimary}>
                                    {settings.processing ? 'Saving…' : 'Save changes'}
                                </button>
                            </form>
                        </Card>
                    )}

                    {can_manage && (
                        <Card>
                            <div className="border-b border-zinc-200 px-5 py-4 dark:border-zinc-800">
                                <SectionTitle>New workspace</SectionTitle>
                            </div>

                            <form onSubmit={createWorkspace} className="space-y-4 p-5">
                                <div>
                                    <label htmlFor="workspace-name" className={labelClass}>
                                        Name
                                    </label>
                                    <input
                                        id="workspace-name"
                                        type="text"
                                        required
                                        value={workspaceForm.data.name}
                                        onChange={(event) => workspaceForm.setData('name', event.target.value)}
                                        className={`mt-1.5 ${inputClass}`}
                                        placeholder="City parcels"
                                    />
                                    <FieldError message={workspaceForm.errors.name} />
                                </div>

                                <div>
                                    <label htmlFor="workspace-slug" className={labelClass}>
                                        Slug <span className="font-normal text-zinc-400">(optional)</span>
                                    </label>
                                    <input
                                        id="workspace-slug"
                                        type="text"
                                        value={workspaceForm.data.slug}
                                        onChange={(event) => workspaceForm.setData('slug', event.target.value)}
                                        className={`mt-1.5 ${inputClass}`}
                                        placeholder="city-parcels"
                                    />
                                    <FieldError message={workspaceForm.errors.slug} />
                                </div>

                                <div>
                                    <label htmlFor="workspace-description" className={labelClass}>
                                        Description
                                    </label>
                                    <textarea
                                        id="workspace-description"
                                        rows={3}
                                        value={workspaceForm.data.description}
                                        onChange={(event) => workspaceForm.setData('description', event.target.value)}
                                        className={`mt-1.5 ${inputClass}`}
                                    />
                                    <FieldError message={workspaceForm.errors.description} />
                                </div>

                                <button type="submit" disabled={workspaceForm.processing} className={buttonPrimary}>
                                    {workspaceForm.processing ? 'Creating…' : 'Create workspace'}
                                </button>
                            </form>
                        </Card>
                    )}
                </div>
            </div>
        </AppLayout>
    );
}
