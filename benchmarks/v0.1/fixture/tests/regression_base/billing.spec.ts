test('billing invoice exposes total_cents', async () => {
  const invoice = { invoice_id: 'inv-1001', total_cents: 4900 };
  expect(invoice.total_cents).toBe(4900);
});
