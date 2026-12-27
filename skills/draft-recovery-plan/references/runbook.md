# Recovery runbook tables

Use a new `runbook` record with the Operational module's recovery template. Keep the ordinary `Steps` section and the `Restore Order` table (`Order | System`). The order is a proposal derived from the source dependencies. Leave it out while any dependency needed for the order is unresolved.

- Use `Recovery Steps` with `Order | System | Owner | Stand-in | Expected Minutes | Check`. Keep the `System` link and order aligned with `Restore Order`. The system must be a governed asset. Owner and stand-in are existing principals, positions, teams, or organizational units. Copy expected minutes or a check only when the source actually identifies them. Add a row when all its values are sourced and represent the step. Keep partial facts with their locators and ask the recovery lead for missing fields.
- Use `Recovery Authorization` with `Authorized By | Start Condition`. Link the named actor as an existing principal, position, team, or organizational unit. Cite the exact condition from its source. Ask the service owner when either is missing or ambiguous. A planned operator or a record owner does not establish startup authorization.
- Keep `Approval` absent from the draft. Its fields are `Approved By | Approved Version | Approved At`. A person records approval for the exact plan version after reviewing that version. A signature or approval of an older plan stays with its historic version.

In the source ledger, identify the table, system or authorization row, field and source locator for each copied value. Keep questions when a required cell is unconfirmed. Run strict validation with the template module and retain the output together with the source ledger.
