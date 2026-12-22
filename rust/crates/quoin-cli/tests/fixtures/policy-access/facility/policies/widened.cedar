permit(principal in Wind::Role::"operator", action, resource is Wind::Turbine);
permit(principal in Wind::Role::"supplier", action == Wind::Action::"read_vibration", resource is Wind::Turbine);
permit(principal in Wind::Role::"supplier", action == Wind::Action::"dispatch", resource is Wind::Turbine);
