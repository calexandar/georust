import { Head, Link, usePage } from '@inertiajs/react';
import type { ReactNode } from 'react';

import type { SharedProps } from '../types';

const navigation = [
    { href: '/dashboard', label: 'Dashboard' },
    { href: '/organizations', label: 'Organizations' },
    { href: '/settings', label: 'Settings' },
];

export default function AppLayout({ title, children }: { title: string; children: ReactNode }) {
    const { props, url, flash } = usePage<SharedProps>();
    const user = props.auth.user;
    const toast = typeof flash.toast === 'string' ? flash.toast : null;
    const error = typeof flash.error === 'string' ? flash.error : null;

    return (
        <>
            <Head title={`${title} — ${props.name}`} />

            <div className="min-h-screen bg-zinc-50 text-zinc-900 dark:bg-zinc-950 dark:text-zinc-100">
                <header className="border-b border-zinc-200 bg-white dark:border-zinc-800 dark:bg-zinc-900">
                    <div className="mx-auto flex max-w-6xl items-center justify-between gap-6 px-4 py-3 sm:px-6 lg:px-8">
                        <div className="flex items-center gap-8">
                            <Link href="/dashboard" className="text-base font-semibold tracking-tight">
                                GeoRust
                            </Link>

                            <nav className="hidden items-center gap-1 sm:flex">
                                {navigation.map((item) => {
                                    const active = url.startsWith(item.href);

                                    return (
                                        <Link
                                            key={item.href}
                                            href={item.href}
                                            className={`rounded-lg px-3 py-1.5 text-sm font-medium transition ${
                                                active
                                                    ? 'bg-zinc-100 text-zinc-900 dark:bg-zinc-800 dark:text-zinc-100'
                                                    : 'text-zinc-600 hover:bg-zinc-100 hover:text-zinc-900 dark:text-zinc-400 dark:hover:bg-zinc-800 dark:hover:text-zinc-100'
                                            }`}
                                        >
                                            {item.label}
                                        </Link>
                                    );
                                })}
                            </nav>
                        </div>

                        <div className="flex items-center gap-3">
                            {user && (
                                <div className="hidden text-right sm:block">
                                    <p className="text-sm font-medium">{user.name}</p>
                                    <p className="text-xs text-zinc-500 dark:text-zinc-400">{user.email}</p>
                                </div>
                            )}

                            <Link
                                href="/logout"
                                method="post"
                                as="button"
                                className="rounded-lg border border-zinc-300 px-3 py-1.5 text-sm font-medium text-zinc-700 transition hover:bg-zinc-50 dark:border-zinc-700 dark:text-zinc-200 dark:hover:bg-zinc-800"
                            >
                                Log out
                            </Link>
                        </div>
                    </div>

                    <nav className="flex items-center gap-1 border-t border-zinc-200 px-4 py-2 sm:hidden dark:border-zinc-800">
                        {navigation.map((item) => (
                            <Link
                                key={item.href}
                                href={item.href}
                                className="rounded-lg px-3 py-1.5 text-sm font-medium text-zinc-600 hover:bg-zinc-100 dark:text-zinc-400 dark:hover:bg-zinc-800"
                            >
                                {item.label}
                            </Link>
                        ))}
                    </nav>
                </header>

                <main className="mx-auto max-w-6xl px-4 py-8 sm:px-6 lg:px-8">
                    {(toast || props.status) && (
                        <div
                            role="status"
                            className="mb-6 rounded-lg border border-emerald-200 bg-emerald-50 px-4 py-3 text-sm text-emerald-800 dark:border-emerald-900/60 dark:bg-emerald-950/40 dark:text-emerald-200"
                        >
                            {toast ?? props.status}
                        </div>
                    )}

                    {error && (
                        <div
                            role="alert"
                            className="mb-6 rounded-lg border border-red-200 bg-red-50 px-4 py-3 text-sm text-red-800 dark:border-red-900/60 dark:bg-red-950/40 dark:text-red-200"
                        >
                            {error}
                        </div>
                    )}

                    {children}
                </main>
            </div>
        </>
    );
}
