import { useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import AppLayout from '../../components/AppLayout';
import { buttonPrimary, Card, FieldError, inputClass, labelClass, PageHeader, SectionTitle } from '../../components/ui';
import { formatDate } from '../../format';
import type { User } from '../../types';

export default function Index({ user }: { user: User }) {
    const profile = useForm({
        name: user.name,
        email: user.email,
    });

    const password = useForm({
        current_password: '',
        password: '',
        password_confirmation: '',
    });

    function updateProfile(event: FormEvent<HTMLFormElement>) {
        event.preventDefault();
        profile.patch('/settings/profile', { preserveScroll: true });
    }

    function updatePassword(event: FormEvent<HTMLFormElement>) {
        event.preventDefault();
        password.patch('/settings/password', {
            preserveScroll: true,
            onSuccess: () => password.reset(),
        });
    }

    return (
        <AppLayout title="Settings">
            <PageHeader title="Settings" description="Manage your account details and password." />

            <div className="grid gap-6 lg:grid-cols-2">
                <Card>
                    <div className="border-b border-zinc-200 px-5 py-4 dark:border-zinc-800">
                        <SectionTitle>Profile</SectionTitle>
                    </div>

                    <form onSubmit={updateProfile} className="space-y-4 p-5">
                        <div>
                            <label htmlFor="profile-name" className={labelClass}>
                                Name
                            </label>
                            <input
                                id="profile-name"
                                type="text"
                                required
                                value={profile.data.name}
                                onChange={(event) => profile.setData('name', event.target.value)}
                                className={`mt-1.5 ${inputClass}`}
                            />
                            <FieldError message={profile.errors.name} />
                        </div>

                        <div>
                            <label htmlFor="profile-email" className={labelClass}>
                                Email
                            </label>
                            <input
                                id="profile-email"
                                type="email"
                                required
                                value={profile.data.email}
                                onChange={(event) => profile.setData('email', event.target.value)}
                                className={`mt-1.5 ${inputClass}`}
                            />
                            <FieldError message={profile.errors.email} />
                        </div>

                        <button type="submit" disabled={profile.processing} className={buttonPrimary}>
                            {profile.processing ? 'Saving…' : 'Save profile'}
                        </button>
                    </form>
                </Card>

                <Card>
                    <div className="border-b border-zinc-200 px-5 py-4 dark:border-zinc-800">
                        <SectionTitle>Password</SectionTitle>
                    </div>

                    <form onSubmit={updatePassword} className="space-y-4 p-5">
                        <div>
                            <label htmlFor="current-password" className={labelClass}>
                                Current password
                            </label>
                            <input
                                id="current-password"
                                type="password"
                                autoComplete="current-password"
                                required
                                value={password.data.current_password}
                                onChange={(event) => password.setData('current_password', event.target.value)}
                                className={`mt-1.5 ${inputClass}`}
                            />
                            <FieldError message={password.errors.current_password} />
                        </div>

                        <div>
                            <label htmlFor="new-password" className={labelClass}>
                                New password
                            </label>
                            <input
                                id="new-password"
                                type="password"
                                autoComplete="new-password"
                                required
                                value={password.data.password}
                                onChange={(event) => password.setData('password', event.target.value)}
                                className={`mt-1.5 ${inputClass}`}
                            />
                            <FieldError message={password.errors.password} />
                        </div>

                        <div>
                            <label htmlFor="confirm-password" className={labelClass}>
                                Confirm new password
                            </label>
                            <input
                                id="confirm-password"
                                type="password"
                                autoComplete="new-password"
                                required
                                value={password.data.password_confirmation}
                                onChange={(event) => password.setData('password_confirmation', event.target.value)}
                                className={`mt-1.5 ${inputClass}`}
                            />
                        </div>

                        <button type="submit" disabled={password.processing} className={buttonPrimary}>
                            {password.processing ? 'Updating…' : 'Update password'}
                        </button>

                        <p className="text-xs text-zinc-500 dark:text-zinc-400">
                            Changing your password signs out your other sessions.
                        </p>
                    </form>
                </Card>
            </div>

            <Card className="mt-6 p-5">
                <h2 className="text-sm font-semibold text-zinc-900 dark:text-zinc-100">Account</h2>
                <dl className="mt-3 grid gap-3 text-sm sm:grid-cols-3">
                    <div>
                        <dt className="text-zinc-500 dark:text-zinc-400">User ID</dt>
                        <dd className="mt-0.5 font-mono">{user.id}</dd>
                    </div>
                    <div>
                        <dt className="text-zinc-500 dark:text-zinc-400">Joined</dt>
                        <dd className="mt-0.5">{formatDate(user.created_at)}</dd>
                    </div>
                    <div>
                        <dt className="text-zinc-500 dark:text-zinc-400">Email verified</dt>
                        <dd className="mt-0.5">
                            {user.email_verified_at ? formatDate(user.email_verified_at) : 'Not verified'}
                        </dd>
                    </div>
                </dl>
            </Card>
        </AppLayout>
    );
}
