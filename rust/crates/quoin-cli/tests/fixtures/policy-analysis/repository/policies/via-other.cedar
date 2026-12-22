permit(principal in ClinicApp::Role::"clinician", action == ClinicApp::Action::"view", resource is ClinicApp::Document);
permit(principal in ClinicApp::Role::"auditor", action == ClinicApp::Action::"view", resource is ClinicApp::Document);
