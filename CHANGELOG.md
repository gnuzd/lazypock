# Changelog

## [0.37.0](https://github.com/gnuzd/lazypock/compare/v0.36.0...v0.37.0) (2026-12-26)


### Features

* **plugins:** add record-create host API ([e4883ed](https://github.com/gnuzd/lazypock/commit/e4883ede9bf9913d7c6d7cf6f442a21195d77ec0))
* **plugins:** add record-create host API ([bfd9dc4](https://github.com/gnuzd/lazypock/commit/bfd9dc42d485d4bd32ca9d1fd0b547a9d172cdac))

## [0.36.0](https://github.com/gnuzd/lazypock/compare/v0.35.0...v0.36.0) (2026-12-26)


### Features

* **plugins:** declare and reconcile plugin-owned collections ([0fe1351](https://github.com/gnuzd/lazypock/commit/0fe13516814f08d83293973fc642d0bf4e1bb7df))
* **studio:** add delete collection action ([4f9131f](https://github.com/gnuzd/lazypock/commit/4f9131f5dde5bb33502283c1b1e98b8d5c495eba))
* **studio:** add delete collection action ([7cd85ad](https://github.com/gnuzd/lazypock/commit/7cd85adc6b20853c5d65b8e415b5b4458cd1e104))

## [0.35.0](https://github.com/gnuzd/lazypock/compare/v0.34.1...v0.35.0) (2026-12-25)


### Features

* **plugins:** add signed sandboxed plugin foundation ([f600713](https://github.com/gnuzd/lazypock/commit/f600713564a63723d26b7b852470a67fd86bc1b8))
* **plugins:** dispatch hooks and crons, Studio manager, CLI ([878d3f3](https://github.com/gnuzd/lazypock/commit/878d3f3886ef498f13788a690b8c5c2961870143))
* **plugins:** signed sandboxed plugin foundation ([6ca6d36](https://github.com/gnuzd/lazypock/commit/6ca6d36fd7fe4ce7164e5bf258c0919859738704))


### Bug Fixes

* **plugins:** finish plugin runtime fixes and update migration assertions ([63238fa](https://github.com/gnuzd/lazypock/commit/63238faf6e3f0488fbf734b19ec52c72bc9df3d2))

## [0.34.1](https://github.com/gnuzd/lazypock/compare/v0.34.0...v0.34.1) (2026-12-18)


### Bug Fixes

* **db:** send the policy NOTICE level as its own statement ([b99824d](https://github.com/gnuzd/lazypock/commit/b99824d4fd9931a02bf08a0e1148c4c06039d301))
* **studio:** escape a failed connect, stop delete from opening a project ([de1a4d7](https://github.com/gnuzd/lazypock/commit/de1a4d730a559bd9f2179b3cda90a10f0d74382d))

## [0.34.0](https://github.com/gnuzd/lazypock/compare/v0.33.0...v0.34.0) (2026-12-13)


### Features

* **studio:** add SQL console and schema-aware cron SQL ([4344593](https://github.com/gnuzd/lazypock/commit/43445937b07aedfb589c023e2760cc34a1f6c374))

## [0.33.0](https://github.com/gnuzd/lazypock/compare/v0.32.0...v0.33.0) (2026-12-12)


### Features

* **studio:** stream assistant replies and reasoning, add ask_options picker ([5899bc9](https://github.com/gnuzd/lazypock/commit/5899bc98fcfcb77ebca339e9654960152a2d1924))

## [0.32.0](https://github.com/gnuzd/lazypock/compare/v0.31.1...v0.32.0) (2026-12-12)


### Features

* **auth:** a second factor, TOTP or recovery code, between the password and the session ([7f1be61](https://github.com/gnuzd/lazypock/commit/7f1be614283b2e58ef1fb9766af56ad8580f81f5))
* **auth:** any OpenID provider, Apple included ([3c8591b](https://github.com/gnuzd/lazypock/commit/3c8591b692058f428cd6d571de7eca1fccc8f14c))
* **auth:** mailed codes, a second factor, sign-in providers ([42fcb04](https://github.com/gnuzd/lazypock/commit/42fcb047399f3e4dfe059ee1fbfc7b8d8a1cb440))
* **auth:** sign in through Google or GitHub ([0936143](https://github.com/gnuzd/lazypock/commit/0936143eccc77d2d0699c5211cfc23f339177aa9))
* **auth:** sign in with a mailed one-time code ([2f0dcdf](https://github.com/gnuzd/lazypock/commit/2f0dcdfa0f0961289e9efbcc6f4bc36051c5f5cb))
* **studio:** add a sign-in provider from a list, not a blank row ([8047204](https://github.com/gnuzd/lazypock/commit/8047204abdee7c5f1d1f97dd95e3cf2c7a80eedb))
* **studio:** an AI assistant that builds the backend from chat ([e310cfc](https://github.com/gnuzd/lazypock/commit/e310cfc06463e352a248a09d3af84a2c433e0647))
* **studio:** sign-in providers, and a read-only look at the system tables ([4365dc7](https://github.com/gnuzd/lazypock/commit/4365dc72b653d8be5a49e67c7ffe2e5bef0aa4f8))


### Bug Fixes

* **auth:** believe X-Forwarded-* only from a trusted proxy ([e0db8be](https://github.com/gnuzd/lazypock/commit/e0db8be689aefd8e35397b63341c1f48a6ff2b08))
* **auth:** count attempts per account and address, and budget the mail ([bc85c06](https://github.com/gnuzd/lazypock/commit/bc85c061292d35e543bbbe09795a7fd95267418a))
* **auth:** end the other sessions when a password changes ([cc96ce4](https://github.com/gnuzd/lazypock/commit/cc96ce4a00c40bbb8232638582bbdca3d09146b0))
* **auth:** keep tokens out of the log and refuse plaintext credentials ([e1b21b3](https://github.com/gnuzd/lazypock/commit/e1b21b3acca0fedb93ddd5eaa6e3e1baed76588c))
* **auth:** mail a password reset off the request path ([eda287b](https://github.com/gnuzd/lazypock/commit/eda287b5b3c586c6b37509a70c14bba171b908de))
* **auth:** pin the argon2 parameters and upgrade old hashes ([099d247](https://github.com/gnuzd/lazypock/commit/099d247eff4cd98fd5d98eb5f868b1b8c47b9308))
* **auth:** refuse an over-long password before argon2 runs ([db275d1](https://github.com/gnuzd/lazypock/commit/db275d1716da0f483fcac680397eee8ec22f3a73))
* **auth:** revoke the family when a rotated token comes back ([af46607](https://github.com/gnuzd/lazypock/commit/af46607a321831af87ab36c8be9a45f01b5e5e90))
* **auth:** sweep dead sessions and stop writing on every request ([8e1e346](https://github.com/gnuzd/lazypock/commit/8e1e346ddcce9f85bfa32c2d817864f6fb2fc883))
* **files:** crop a variant to exactly the size asked for ([6ba3cb6](https://github.com/gnuzd/lazypock/commit/6ba3cb62ef64b7a8559a9b74c5331cb088de9799))

## [0.31.1](https://github.com/gnuzd/lazypock/compare/v0.31.0...v0.31.1) (2026-12-11)


### Bug Fixes

* bind the HTTP listener to the configured address ([e798f81](https://github.com/gnuzd/lazypock/commit/e798f81d4d1f2bbe202b849dcbdc76f0f4316aab))

## [0.31.0](https://github.com/gnuzd/lazypock/compare/v0.30.0...v0.31.0) (2026-12-11)


### Features

* a compose file and an env example for the server ([476eeaa](https://github.com/gnuzd/lazypock/commit/476eeaa59170a53570d72eea0319ef6a901d31c1))
* a compose file and an env example for the server ([a1e5dbf](https://github.com/gnuzd/lazypock/commit/a1e5dbf687ad6b37d31da7789932185b76cbcd7c))
