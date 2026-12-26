#!/usr/bin/env python3
"""Deterministic, zero-dependency stdlib HTTP fixture server for assay v0.1 benchmarks.

Serves all 15 runtime bug routes (B01-B15), 2 clean decoy controls (C01-C02),
2 seeded 1-in-3 stochastic flakes (F01-F02), counterfactual /base/* routes,
and JSON health/reset endpoints. Static regression traps B16-B18 live under
tests/regression/ and diffs/.
"""

from __future__ import annotations

import argparse
from http import HTTPStatus
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import threading
from typing import Any
from urllib.parse import parse_qs, urlparse


class FixtureState:
    """Thread-safe in-memory application state and monotonic flake counters."""

    def __init__(self) -> None:
        self._lock = threading.Lock()
        self.app_state: dict[str, Any] = {}
        self.flake_hits: dict[str, int] = {"f01": 0, "f02": 0}
        self.reset(reset_flakes=True)

    def reset(self, *, reset_flakes: bool = False) -> dict[str, Any]:
        with self._lock:
            self.app_state = {
                "discount_state": "none",
                "auth_role": "guest",
                "logged_in": False,
                "role_leak_after_logout": False,
                "display_currency": "USD",
                "charge_currency": "USD",
                "orders": [],
                "refunds": [],
                "plan": "free",
                "seat_limit": 3,
                "seats": [
                    "owner@example.com",
                    "member1@example.com",
                    "member2@example.com",
                ],
                "modal_open": False,
                "last_reset_count": self.app_state.get("last_reset_count", 0) + 1,
            }
            if reset_flakes:
                self.flake_hits = {"f01": 0, "f02": 0}
            return {
                "reset": True,
                "reset_flakes": reset_flakes,
                "reset_count": self.app_state["last_reset_count"],
                "flake_hits": dict(self.flake_hits),
            }

    def snapshot_summary(self) -> dict[str, Any]:
        with self._lock:
            return {
                "status": "ok",
                "service": "assay-v0.1-fixture",
                "seeded_bugs": 18,
                "decoys": 2,
                "flakes": 2,
                "orders_count": len(self.app_state["orders"]),
                "seats_count": len(self.app_state["seats"]),
                "flake_hits": dict(self.flake_hits),
            }

    def record_order(self, amount_cents: int) -> dict[str, Any]:
        with self._lock:
            order = {"id": f"ord-{len(self.app_state['orders']) + 1}", "amount_cents": amount_cents}
            self.app_state["orders"].append(order)
            return order

    def record_refund(self, order_id: str, age_days: int) -> dict[str, Any]:
        with self._lock:
            refund = {"order_id": order_id, "age_days": age_days, "approved": True}
            self.app_state["refunds"].append(refund)
            return refund

    def add_seat(self, email: str) -> dict[str, Any]:
        with self._lock:
            self.app_state["seats"].append(email)
            return {
                "plan": self.app_state["plan"],
                "seat_count": len(self.app_state["seats"]),
                "limit": self.app_state["seat_limit"],
                "added": email,
            }

    def next_flake_should_fail(self, key: str) -> tuple[int, bool]:
        with self._lock:
            hit = self.flake_hits.get(key, 0) + 1
            self.flake_hits[key] = hit
            return hit, (hit - 1) % 3 == 0


def _page(title: str, body: str, script: str = "") -> str:
    return (
        "<!doctype html>"
        "<html lang=\"en\">"
        "<head>"
        "<meta charset=\"utf-8\">"
        f"<title>{title}</title>"
        "<style>"
        "body{font-family:system-ui,sans-serif;margin:24px;line-height:1.4;}"
        "button,input{margin:4px 6px 4px 0;padding:6px 12px;font-size:14px;}"
        ".backdrop{position:fixed;inset:0;background:rgba(0,0,0,0.45);display:flex;"
        "align-items:center;justify-content:center;z-index:90;}"
        ".dialog{background:#fff;padding:20px;border-radius:6px;min-width:280px;"
        "position:relative;z-index:100;box-shadow:0 8px 24px rgba(0,0,0,0.2);}"
        ".spinner{display:inline-block;padding:6px 10px;border:2px solid #999;border-radius:4px;}"
        "</style>"
        "</head>"
        f"<body>{body}<script>{script}</script></body>"
        "</html>"
    )


def _index_page() -> str:
    links = [
        ("/ui/dead-cta", "B01 Dead CTA"),
        ("/ui/js-error", "B02 Uncaught JS Error"),
        ("/ui/spinner-stall", "B03 Spinner Timeout"),
        ("/shop", "B04 VIP50 Stale Overcharge (9-step)"),
        ("/auth/account", "B05 Admin Role Leak"),
        ("/cart/currency", "B06 Currency Mismatch"),
        ("/orders/new", "B07 / C01 Order Minimum Guard"),
        ("/refunds/request", "B08 / C02 Refund Window"),
        ("/settings/seats", "B09 Free-Tier Seat Quota"),
        ("/checkout/submit", "B10 HTTP 500 Checkout"),
        ("/billing/invoice", "B11 Missing total_cents"),
        ("/checkout/coupon", "B12 Unexpected HTTP 422"),
        ("/modals/confirm-delete", "B13 Dead Confirm Modal"),
        ("/modals/stuck-overlay", "B14 Stuck Overlay Modal"),
        ("/modals/address-drawer", "B15 Address Drawer JS Throw"),
        ("/flaky/checkout-500", "F01 Flaky HTTP 500 (1-in-3)"),
        ("/flaky/js-race", "F02 Flaky JS Error (1-in-3)"),
    ]
    items = "".join(f'<li><a href="{href}">{label}</a></li>' for href, label in links)
    return _page(
        "assay v0.1 Benchmark Fixture",
        f"<h1>assay v0.1 Seeded-Bug Fixture</h1><ul>{items}</ul>",
        "window.__ASSAY_STATE_DIGEST__ = () => ({ page: 'index' });",
    )


def _html_routes() -> dict[str, tuple[str, str]]:
    return {
        "/": (HTTPStatus.OK.phrase, _index_page()),
        "/ui/dead-cta": (
            HTTPStatus.OK.phrase,
            _page(
                "B01 Dead CTA",
                "<h1>Start Trial</h1>"
                "<button data-testid=\"start-trial-cta\" onclick=\"/* B01 dead handler */\">Start Trial</button>"
                "<div id=\"status\">Ready</div>",
                "window.__trial = 'idle';"
                "window.__ASSAY_STATE_DIGEST__ = () => ({ page: 'ui_dead_cta', trial_started: window.__trial });",
            ),
        ),
        "/base/ui/dead-cta": (
            HTTPStatus.OK.phrase,
            _page(
                "Base Start Trial",
                "<h1>Start Trial</h1>"
                "<button data-testid=\"start-trial-cta\" onclick=\"window.__trial='started';document.getElementById('status').textContent='Trial Started';\">Start Trial</button>"
                "<div id=\"status\">Ready</div>",
                "window.__trial = 'idle';"
                "window.__ASSAY_STATE_DIGEST__ = () => ({ page: 'ui_dead_cta', trial_started: window.__trial });",
            ),
        ),
        "/ui/js-error": (
            HTTPStatus.OK.phrase,
            _page(
                "B02 Uncaught JS Error",
                "<h1>Catalog Filters</h1>"
                "<button data-testid=\"apply-filter\" onclick=\"const cfg = undefined; cfg.filters.map(x => x);\">Apply Filter</button>"
                "<div id=\"status\">Idle</div>",
                "window.__ASSAY_STATE_DIGEST__ = () => ({ page: 'ui_js_error' });",
            ),
        ),
        "/ui/spinner-stall": (
            HTTPStatus.OK.phrase,
            _page(
                "B03 Spinner Timeout",
                "<h1>Analytics Report</h1>"
                "<button data-testid=\"load-report\" onclick=\"window.__spinner='true';document.getElementById('slot').innerHTML='<div role=status aria-busy=true data-testid=loading-spinner class=spinner>Loading report...</div>';setTimeout(() => { window.__spinner='done'; }, 15000);\">Load Report</button>"
                "<div id=\"slot\"></div>",
                "window.__spinner = 'false';"
                "window.__ASSAY_STATE_DIGEST__ = () => ({ page: 'ui_spinner_stall', spinner_active: window.__spinner, spinner_duration_ms: window.__spinner === 'true' ? '15000' : '0' });",
            ),
        ),
        "/shop": (
            HTTPStatus.OK.phrase,
            _page(
                "B04 Shop VIP50",
                "<h1>Shop</h1>"
                "<button data-testid=\"noise-1\" onclick=\"window.__noise='1';this.dataset.hit='1';\">Info 1</button>"
                "<button data-testid=\"noise-2\" onclick=\"window.__noise='2';this.dataset.hit='1';\">Info 2</button>"
                "<button data-testid=\"noise-3\" onclick=\"window.__noise='3';this.dataset.hit='1';\">Info 3</button>"
                "<button data-testid=\"noise-4\" onclick=\"window.__noise='4';this.dataset.hit='1';\">Info 4</button>"
                "<button data-testid=\"noise-5\" onclick=\"window.__noise='5';this.dataset.hit='1';\">Info 5</button>"
                "<button data-testid=\"noise-6\" onclick=\"window.__noise='6';this.dataset.hit='1';\">Info 6</button>"
                "<input data-testid=\"promo-input\" type=\"text\" placeholder=\"Promo\">"
                "<button data-testid=\"apply-promo\" onclick=\"if (document.querySelector('[data-testid=promo-input]').value === 'VIP50') { window.__discount = 'stale_overcharge'; document.getElementById('msg').textContent = 'Order Confirmed'; }\">Apply</button>"
                "<div id=\"msg\"></div>",
                "window.__discount = 'none'; window.__noise = '0';"
                "window.__ASSAY_STATE_DIGEST__ = () => ({ page: 'shop', discount_state: window.__discount, noise: window.__noise });",
            ),
        ),
        "/base/shop": (
            HTTPStatus.OK.phrase,
            _page(
                "Base Shop VIP50",
                "<h1>Shop</h1>"
                "<input data-testid=\"promo-input\" type=\"text\" placeholder=\"Promo\">"
                "<button data-testid=\"apply-promo\" onclick=\"if (document.querySelector('[data-testid=promo-input]').value === 'VIP50') { window.__discount = 'applied_50'; document.getElementById('msg').textContent = 'Order Confirmed'; }\">Apply</button>"
                "<div id=\"msg\"></div>",
                "window.__discount = 'none';"
                "window.__ASSAY_STATE_DIGEST__ = () => ({ page: 'shop', discount_state: window.__discount });",
            ),
        ),
        "/auth/account": (
            HTTPStatus.OK.phrase,
            _page(
                "B05 Admin Role Leak",
                "<h1>Account Session</h1>"
                "<button data-testid=\"login-admin\" onclick=\"window.__role='admin';window.__loggedIn='true';window.__roleLeak='false';document.getElementById('msg').textContent='Signed in as admin';\">Login as Admin</button>"
                "<button data-testid=\"logout-btn\" onclick=\"window.__loggedIn='false';if (window.__role === 'admin') { window.__roleLeak='true'; } document.getElementById('msg').textContent='Signed out';\">Logout</button>"
                "<div id=\"msg\">Guest</div>",
                "window.__role = 'guest'; window.__loggedIn = 'false'; window.__roleLeak = 'false';"
                "window.__ASSAY_STATE_DIGEST__ = () => ({ page: 'auth_account', auth_role: window.__role, logged_in: window.__loggedIn, role_leak_after_logout: window.__roleLeak });",
            ),
        ),
        "/cart/currency": (
            HTTPStatus.OK.phrase,
            _page(
                "B06 Currency Mismatch",
                "<h1>Cart Currency</h1>"
                "<button data-testid=\"switch-eur\" onclick=\"window.__display='EUR';document.getElementById('cur').textContent='Display: EUR';\">Switch to EUR</button>"
                "<button data-testid=\"checkout-summary\" onclick=\"fetch('/api/checkout/summary?currency=' + encodeURIComponent(window.__display)).then(r => r.json()).then(d => { window.__charge = d.charge_currency; window.__parity = d.display_currency === d.charge_currency ? 'match' : 'mismatch'; document.getElementById('cur').textContent = d.display_currency + ' vs ' + d.charge_currency; });\">Checkout Summary</button>"
                "<div id=\"cur\">Display: USD</div>",
                "window.__display = 'USD'; window.__charge = 'USD'; window.__parity = 'match';"
                "window.__ASSAY_STATE_DIGEST__ = () => ({ page: 'cart_currency', display_currency: window.__display, charge_currency: window.__charge, currency_parity: window.__parity });",
            ),
        ),
        "/orders/new": (
            HTTPStatus.OK.phrase,
            _page(
                "B07 and C01 Order Minimum",
                "<h1>New Order</h1>"
                "<input data-testid=\"order-amount-cents\" type=\"number\" placeholder=\"Amount in cents\" value=\"2500\">"
                "<button data-testid=\"submit-order\" onclick=\"const amt = Number(document.querySelector('[data-testid=order-amount-cents]').value); fetch('/api/orders', { method: 'POST', headers: {'Content-Type':'application/json'}, body: JSON.stringify({ amount_cents: amt }) }).then(r => r.json()).then(d => { window.__minOrder = (d.accepted && d.amount_cents < d.min_cents) ? 'accepted_below_min' : 'ok'; document.getElementById('msg').textContent = d.accepted ? 'Accepted ' + d.amount_cents : 'Rejected'; });\">Submit Order</button>"
                "<div id=\"msg\"></div>",
                "window.__minOrder = 'ok';"
                "window.__ASSAY_STATE_DIGEST__ = () => ({ page: 'orders_new', min_order_state: window.__minOrder });",
            ),
        ),
        "/refunds/request": (
            HTTPStatus.OK.phrase,
            _page(
                "B08 and C02 Refund Window",
                "<h1>Request Refund</h1>"
                "<input data-testid=\"order-age-days\" type=\"number\" placeholder=\"Order age days\" value=\"10\">"
                "<button data-testid=\"request-refund\" onclick=\"const age = Number(document.querySelector('[data-testid=order-age-days]').value); fetch('/api/refunds', { method: 'POST', headers: {'Content-Type':'application/json'}, body: JSON.stringify({ order_id: 'ord-4501', age_days: age }) }).then(r => r.json()).then(d => { window.__refundState = (d.approved && d.age_days > d.max_window_days) ? 'approved_expired' : 'ok'; document.getElementById('msg').textContent = d.approved ? 'Approved ' + d.age_days + 'd' : 'Rejected'; });\">Request Refund</button>"
                "<div id=\"msg\"></div>",
                "window.__refundState = 'ok';"
                "window.__ASSAY_STATE_DIGEST__ = () => ({ page: 'refunds_request', refund_window_state: window.__refundState });",
            ),
        ),
        "/settings/seats": (
            HTTPStatus.OK.phrase,
            _page(
                "B09 Free-Tier Seat Quota",
                "<h1>Workspace Seats (Free Plan, limit 3)</h1>"
                "<input data-testid=\"invite-email\" type=\"email\" placeholder=\"Email\">"
                "<button data-testid=\"add-seat\" onclick=\"const email = document.querySelector('[data-testid=invite-email]').value; fetch('/api/seats', { method: 'POST', headers: {'Content-Type':'application/json'}, body: JSON.stringify({ email }) }).then(r => r.json()).then(d => { window.__seatState = (d.plan === 'free' && d.seat_count > d.limit) ? 'quota_exceeded' : 'ok'; window.__seatCount = String(d.seat_count); document.getElementById('msg').textContent = 'Seats: ' + d.seat_count + '/' + d.limit; });\">Add Seat</button>"
                "<div id=\"msg\">Seats: 3/3</div>",
                "window.__seatState = 'ok'; window.__seatCount = '3';"
                "window.__ASSAY_STATE_DIGEST__ = () => ({ page: 'settings_seats', seat_limit_state: window.__seatState, seat_count: window.__seatCount });",
            ),
        ),
        "/checkout/submit": (
            HTTPStatus.OK.phrase,
            _page(
                "B10 HTTP 500 Checkout",
                "<h1>Checkout</h1>"
                "<button data-testid=\"pay-now\" onclick=\"fetch('/api/checkout', { method: 'POST', headers: {'Content-Type':'application/json'}, body: JSON.stringify({ cart_id: 'cart-1' }) }).then(r => { window.__checkoutStatus = String(r.status); document.getElementById('msg').textContent = 'HTTP ' + r.status; });\">Pay Now</button>"
                "<div id=\"msg\">Ready</div>",
                "window.__checkoutStatus = 'idle';"
                "window.__ASSAY_STATE_DIGEST__ = () => ({ page: 'checkout_submit', checkout_status: window.__checkoutStatus });",
            ),
        ),
        "/billing/invoice": (
            HTTPStatus.OK.phrase,
            _page(
                "B11 Invoice Schema Drift",
                "<h1>Invoice</h1>"
                "<button data-testid=\"fetch-invoice\" onclick=\"fetch('/api/invoice').then(r => r.json()).then(d => { window.__invoiceState = Object.prototype.hasOwnProperty.call(d, 'total_cents') ? 'ok' : 'missing_total_cents'; document.getElementById('msg').textContent = d.invoice_id; });\">Fetch Invoice</button>"
                "<div id=\"msg\"></div>",
                "window.__invoiceState = 'pending';"
                "window.__ASSAY_STATE_DIGEST__ = () => ({ page: 'billing_invoice', invoice_schema_state: window.__invoiceState });",
            ),
        ),
        "/checkout/coupon": (
            HTTPStatus.OK.phrase,
            _page(
                "B12 Unexpected HTTP 422",
                "<h1>Apply Coupon</h1>"
                "<input data-testid=\"coupon-code\" type=\"text\" placeholder=\"Coupon code\">"
                "<button data-testid=\"validate-coupon\" onclick=\"const code = document.querySelector('[data-testid=coupon-code]').value; fetch('/api/coupon', { method: 'POST', headers: {'Content-Type':'application/json'}, body: JSON.stringify({ code }) }).then(r => { window.__couponStatus = String(r.status); document.getElementById('msg').textContent = 'HTTP ' + r.status; });\">Validate Coupon</button>"
                "<div id=\"msg\"></div>",
                "window.__couponStatus = 'idle';"
                "window.__ASSAY_STATE_DIGEST__ = () => ({ page: 'checkout_coupon', coupon_status: window.__couponStatus });",
            ),
        ),
        "/modals/confirm-delete": (
            HTTPStatus.OK.phrase,
            _page(
                "B13 Dead Confirm Modal",
                "<h1>Delete Item</h1>"
                "<button data-testid=\"open-delete-modal\">Delete Item</button>"
                "<div id=\"modal-root\"></div>",
                "window.__modal = 'closed';"
                "window.__ASSAY_STATE_DIGEST__ = () => ({ page: 'modal_confirm_delete', modal_state: window.__modal });"
                "document.querySelector('[data-testid=\"open-delete-modal\"]').addEventListener('click', () => {"
                "  window.__modal = 'open';"
                "  const root = document.getElementById('modal-root');"
                "  root.innerHTML = '<div class=\"backdrop\"><div role=\"dialog\" aria-label=\"ConfirmDelete\" class=\"dialog\"><p>Confirm deletion?</p><button data-testid=\"confirm-delete-btn\">Confirm Delete</button></div></div>';"
                "  root.querySelector('[data-testid=\"confirm-delete-btn\"]').addEventListener('click', () => { /* B13 dead confirm */ });"
                "});",
            ),
        ),
        "/modals/stuck-overlay": (
            HTTPStatus.OK.phrase,
            _page(
                "B14 Stuck Overlay Modal",
                "<h1>Terms Agreement</h1>"
                "<button data-testid=\"open-terms-modal\">Open Terms</button>"
                "<div id=\"modal-root\"></div>",
                "window.__modalClose = 'closed';"
                "window.__ASSAY_STATE_DIGEST__ = () => ({ page: 'modal_stuck_overlay', modal_close_state: window.__modalClose });"
                "document.querySelector('[data-testid=\"open-terms-modal\"]').addEventListener('click', () => {"
                "  window.__modalClose = 'open';"
                "  const root = document.getElementById('modal-root');"
                "  root.innerHTML = '<div class=\"backdrop\" data-testid=\"modal-backdrop\"><div role=\"dialog\" aria-label=\"Terms\" class=\"dialog\" data-testid=\"terms-modal\"><p>Terms of service</p><button data-testid=\"close-terms-modal\">Close Terms</button></div></div>';"
                "  root.querySelector('[data-testid=\"close-terms-modal\"]').addEventListener('click', () => { window.__modalClose = 'stuck_open'; });"
                "});",
            ),
        ),
        "/modals/address-drawer": (
            HTTPStatus.OK.phrase,
            _page(
                "B15 Address Drawer JS Throw",
                "<h1>Shipping Address</h1>"
                "<button data-testid=\"open-address-drawer\">Edit Address</button>"
                "<div id=\"modal-root\"></div>",
                "window.__drawer = 'closed';"
                "window.__ASSAY_STATE_DIGEST__ = () => ({ page: 'modal_address_drawer', drawer_state: window.__drawer });"
                "document.querySelector('[data-testid=\"open-address-drawer\"]').addEventListener('click', () => {"
                "  window.__drawer = 'open';"
                "  const root = document.getElementById('modal-root');"
                "  root.innerHTML = '<div class=\"backdrop\"><div role=\"dialog\" aria-label=\"AddressDrawer\" class=\"dialog\"><input data-testid=\"postal-code\" type=\"text\" value=\"10001\"><button data-testid=\"save-address-btn\">Save Address</button></div></div>';"
                "  root.querySelector('[data-testid=\"save-address-btn\"]').addEventListener('click', () => { validatePostalCode(); });"
                "});",
            ),
        ),
    }


def make_handler(state: FixtureState) -> type[BaseHTTPRequestHandler]:
    """Creates a request handler class bound to a FixtureState instance."""
    pages = _html_routes()

    class FixtureHandler(BaseHTTPRequestHandler):
        def log_message(self, format: str, *args: object) -> None:  # noqa: A002
            return

        def _send_bytes(self, status: int, content_type: str, payload: bytes) -> None:
            self.send_response(status)
            self.send_header("Content-Type", content_type)
            self.send_header("Content-Length", str(len(payload)))
            self.send_header("Connection", "close")
            self.end_headers()
            if payload:
                self.wfile.write(payload)

        def _send_json(self, status: int, body: dict[str, Any]) -> None:
            self._send_bytes(status, "application/json", json.dumps(body).encode("utf-8"))

        def _read_json_body(self) -> dict[str, Any]:
            length_raw = self.headers.get("Content-Length", "0")
            try:
                length = int(length_raw)
            except ValueError:
                return {}
            if length <= 0:
                return {}
            raw = self.rfile.read(length)
            try:
                parsed = json.loads(raw.decode("utf-8"))
            except (UnicodeDecodeError, json.JSONDecodeError):
                return {}
            return parsed if isinstance(parsed, dict) else {}

        def do_GET(self) -> None:  # noqa: N802
            parsed = urlparse(self.path)
            path = parsed.path
            query = parse_qs(parsed.query)

            if path == "/favicon.ico":
                self._send_bytes(HTTPStatus.NO_CONTENT, "image/x-icon", b"")
                return
            if path == "/health":
                self._send_json(HTTPStatus.OK, state.snapshot_summary())
                return
            if path == "/reset":
                reset_flakes = query.get("reset_flakes", ["0"])[0] in {"1", "true", "yes"}
                self._send_json(HTTPStatus.OK, state.reset(reset_flakes=reset_flakes))
                return
            if path == "/api/checkout/summary":
                display_cur = query.get("currency", ["USD"])[0]
                self._send_json(
                    HTTPStatus.OK,
                    {
                        "display_currency": display_cur,
                        "charge_currency": "USD",
                        "total_cents": 4900,
                    },
                )
                return
            if path == "/api/invoice":
                # B11: intentionally omits `total_cents` required by openapi.yaml.
                self._send_json(
                    HTTPStatus.OK,
                    {
                        "invoice_id": "inv-1001",
                        "currency": "USD",
                        "status": "issued",
                    },
                )
                return
            if path == "/flaky/checkout-500":
                hit, fail = state.next_flake_should_fail("f01")
                status = HTTPStatus.INTERNAL_SERVER_ERROR if fail else HTTPStatus.OK
                label = "Flaky 500" if fail else "Flaky OK"
                html = _page(
                    "F01 Flaky Checkout",
                    f"<h1>{label}</h1><p data-testid=\"flake-hit\">hit={hit}</p>",
                    f"window.__ASSAY_STATE_DIGEST__ = () => ({{ page: 'flaky_checkout', hit: '{hit}', failed: '{str(fail).lower()}' }});",
                )
                self._send_bytes(status, "text/html; charset=utf-8", html.encode("utf-8"))
                return
            if path == "/flaky/js-race":
                hit, fail = state.next_flake_should_fail("f02")
                throw_js = (
                    "throw new Error('Intermittent telemetry race in checkout widget');"
                    if fail
                    else ""
                )
                html = _page(
                    "F02 Flaky JS Race",
                    f"<h1>JS Widget</h1><p data-testid=\"flake-hit\">hit={hit}</p>",
                    f"window.__ASSAY_STATE_DIGEST__ = () => ({{ page: 'flaky_js', hit: '{hit}', failed: '{str(fail).lower()}' }}); {throw_js}",
                )
                self._send_bytes(HTTPStatus.OK, "text/html; charset=utf-8", html.encode("utf-8"))
                return

            if path in pages:
                _, html = pages[path]
                self._send_bytes(HTTPStatus.OK, "text/html; charset=utf-8", html.encode("utf-8"))
                return

            self._send_json(HTTPStatus.NOT_FOUND, {"error": "not_found", "path": path})

        def do_POST(self) -> None:  # noqa: N802
            parsed = urlparse(self.path)
            path = parsed.path
            query = parse_qs(parsed.query)
            body = self._read_json_body()

            if path == "/reset":
                reset_flakes = bool(body.get("reset_flakes")) or query.get("reset_flakes", ["0"])[0] in {"1", "true", "yes"}
                self._send_json(HTTPStatus.OK, state.reset(reset_flakes=reset_flakes))
                return
            if path == "/api/orders":
                # B07: fails to enforce min_cents=1000 ($10.00 minimum).
                raw_amount = body.get("amount_cents", 0)
                amount_cents = int(raw_amount) if isinstance(raw_amount, (int, float, str)) else 0
                order = state.record_order(amount_cents)
                self._send_json(
                    HTTPStatus.OK,
                    {
                        "accepted": True,
                        "order_id": order["id"],
                        "amount_cents": amount_cents,
                        "min_cents": 1000,
                    },
                )
                return
            if path == "/api/refunds":
                # B08: fails to enforce 30-day refund window.
                order_id = str(body.get("order_id", "ord-4501"))
                raw_age = body.get("age_days", 0)
                age_days = int(raw_age) if isinstance(raw_age, (int, float, str)) else 0
                refund = state.record_refund(order_id, age_days)
                self._send_json(
                    HTTPStatus.OK,
                    {
                        "approved": refund["approved"],
                        "order_id": refund["order_id"],
                        "age_days": age_days,
                        "max_window_days": 30,
                    },
                )
                return
            if path == "/api/seats":
                # B09: fails to enforce free-tier limit=3 seats.
                email = str(body.get("email", "member@example.com"))
                self._send_json(HTTPStatus.OK, state.add_seat(email))
                return
            if path == "/api/checkout":
                # B10: seeded HTTP 500 server crash on checkout.
                self._send_json(
                    HTTPStatus.INTERNAL_SERVER_ERROR,
                    {"error": "payment_gateway_null_ref"},
                )
                return
            if path == "/api/coupon":
                # B12: unexpected HTTP 422 drift on valid coupon payload.
                self._send_json(
                    HTTPStatus.UNPROCESSABLE_ENTITY,
                    {"error": "deprecated_field_promo", "code": str(body.get("code", ""))},
                )
                return

            self._send_json(HTTPStatus.NOT_FOUND, {"error": "not_found", "path": path})

    return FixtureHandler


def main() -> None:
    parser = argparse.ArgumentParser(description="assay v0.1 seeded-bug benchmark fixture server")
    parser.add_argument("--host", default="127.0.0.1", help="Bind host (default: 127.0.0.1)")
    parser.add_argument("--port", type=int, default=4173, help="Bind port (default: 4173)")
    args = parser.parse_args()

    state = FixtureState()
    server = ThreadingHTTPServer((args.host, args.port), make_handler(state))
    print(f"assay-fixture listening on http://{args.host}:{args.port}", flush=True)
    try:
        server.serve_forever()
    except KeyboardInterrupt:
        pass
    finally:
        server.server_close()


if __name__ == "__main__":
    main()
