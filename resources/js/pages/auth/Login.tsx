import { Head, Link, useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { buttonPrimary, FieldError, inputClass, labelClass } from '../../components/ui';

export default function Login() {
    const { data, setData, post, processing, errors } = useForm({
        email: '',
        password: '',
        remember: false,
    });

    function submit(event: FormEvent<HTMLFormElement>) {
        event.preventDefault();
        post('/login');
    }

    return (
        <>
            <Head title="Sign in — GeoRust" />

            <div className="flex min-h-screen items-center justify-center bg-zinc-50 px-4 py-12 dark:bg-zinc-950">
                <div className="w-full max-w-sm">
                    <div className="mb-8 text-center">
                        <Link
                            href="/welcome"
                            className="text-2xl font-semibold tracking-tight text-zinc-900 dark:text-zinc-100"
                        >
                            GeoRust
                        </Link>
                        <p className="mt-2 text-sm text-zinc-500 dark:text-zinc-400">
                            Sign in to manage your organization.
                        </p>
                    </div>

                    <form
                        onSubmit={submit}
                        className="space-y-5 rounded-xl border border-zinc-200 bg-white p-6 shadow-sm dark:border-zinc-800 dark:bg-zinc-900"
                    >
                        <div>
                            <label htmlFor="email" className={labelClass}>
                                Email
                            </label>
                            <input
                                id="email"
                                type="email"
                                autoComplete="email"
                                required
                                value={data.email}
                                onChange={(event) => setData('email', event.target.value)}
                                className={`mt-1.5 ${inputClass}`}
                            />
                            <FieldError message={errors.email} />
                        </div>

                        <div>
                            <label htmlFor="password" className={labelClass}>
                                Password
                            </label>
                            <input
                                id="password"
                                type="password"
                                autoComplete="current-password"
                                required
                                value={data.password}
                                onChange={(event) => setData('password', event.target.value)}
                                className={`mt-1.5 ${inputClass}`}
                            />
                            <FieldError message={errors.password} />
                        </div>

                        <label className="flex items-center gap-2 text-sm text-zinc-600 dark:text-zinc-400">
                            <input
                                type="checkbox"
                                checked={data.remember}
                                onChange={(event) => setData('remember', event.target.checked)}
                                className="h-4 w-4 rounded border-zinc-300 text-indigo-600 focus:ring-indigo-500"
                            />
                            Remember me
                        </label>

                        <button type="submit" disabled={processing} className={`w-full ${buttonPrimary}`}>
                            {processing ? 'Signing in…' : 'Sign in'}
                        </button>

                        <p className="text-center text-sm text-zinc-500 dark:text-zinc-400">
                            No account yet?{' '}
                            <Link
                                href="/register"
                                className="font-medium text-indigo-600 hover:text-indigo-500 dark:text-indigo-400"
                            >
                                Create one
                            </Link>
                        </p>
                    </form>
                </div>
            </div>
        </>
    );
}
