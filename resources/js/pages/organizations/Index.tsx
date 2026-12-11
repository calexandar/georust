import { Link, useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import AppLayout from '../../components/AppLayout';
import {
    buttonPrimary,
    Card,
    EmptyState,
    FieldError,
    inputClass,
    labelClass,
    PageHeader,
    RoleBadge,
} from '../../components/ui';
import type { OrganizationMember } from '../../types';

export default function Index({ memberships }: { memberships: OrganizationMember[] }) {
    const { data, setData, post, processing, errors, reset, transform } = useForm({
        name: '',
        slug: '',
    });

    function submit(event: FormEvent<HTMLFormElement>) {
        event.preventDefault();

        transform((form) => ({
            ...form,
            slug: form.slug.trim() === '' ? null : form.slug.trim(),
        }));

        post('/organizations', {
            onSuccess: () => reset(),
        });
    }

    return (
        <AppLayout title="Organizations">
            <PageHeader
                title="Organizations"
                description="Every workspace, token, and audit record belongs to an organization."
            />

            <div className="grid gap-6 lg:grid-cols-3">
                <div className="lg:col-span-2">
                    <Card>
                        <div className="border-b border-zinc-200 px-5 py-4 dark:border-zinc-800">
                            <h2 className="text-sm font-semibold text-zinc-900 dark:text-zinc-100">
                                Your organizations
                            </h2>
                        </div>

                        {memberships.length === 0 ? (
                            <div className="p-5">
                                <EmptyState>Create your first organization using the form.</EmptyState>
                            </div>
                        ) : (
                            <ul className="divide-y divide-zinc-200 dark:divide-zinc-800">
                                {memberships.map((membership) => (
                                    <li
                                        key={membership.id}
                                        className="flex items-center justify-between gap-4 px-5 py-4"
                                    >
                                        <div>
                                            <Link
                                                href={`/organizations/${membership.organization_id}`}
                                                className="font-medium text-zinc-900 hover:text-indigo-600 dark:text-zinc-100 dark:hover:text-indigo-400"
                                            >
                                                {membership.organization?.name ??
                                                    `Organization #${membership.organization_id}`}
                                            </Link>
                                            <p className="text-sm text-zinc-500 dark:text-zinc-400">
                                                {membership.organization?.slug}
                                            </p>
                                        </div>
                                        <RoleBadge role={membership.role} />
                                    </li>
                                ))}
                            </ul>
                        )}
                    </Card>
                </div>

                <Card className="h-fit">
                    <div className="border-b border-zinc-200 px-5 py-4 dark:border-zinc-800">
                        <h2 className="text-sm font-semibold text-zinc-900 dark:text-zinc-100">New organization</h2>
                    </div>

                    <form onSubmit={submit} className="space-y-4 p-5">
                        <div>
                            <label htmlFor="name" className={labelClass}>
                                Name
                            </label>
                            <input
                                id="name"
                                type="text"
                                required
                                value={data.name}
                                onChange={(event) => setData('name', event.target.value)}
                                className={`mt-1.5 ${inputClass}`}
                                placeholder="Acme GIS"
                            />
                            <FieldError message={errors.name} />
                        </div>

                        <div>
                            <label htmlFor="slug" className={labelClass}>
                                Slug <span className="font-normal text-zinc-400">(optional)</span>
                            </label>
                            <input
                                id="slug"
                                type="text"
                                value={data.slug}
                                onChange={(event) => setData('slug', event.target.value)}
                                className={`mt-1.5 ${inputClass}`}
                                placeholder="acme-gis"
                            />
                            <FieldError message={errors.slug} />
                        </div>

                        <button type="submit" disabled={processing} className={`w-full ${buttonPrimary}`}>
                            {processing ? 'Creating…' : 'Create organization'}
                        </button>
                    </form>
                </Card>
            </div>
        </AppLayout>
    );
}
